//! Every input of a run: gathered before anything is written, then read on the thread
//! pool and handed over in order.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Condvar, Mutex};
use std::{io, thread};

use recite::error::ReciteError;
use recite::lint::Linter;
use recite::report::Failure;
use recite::source::SourceFormat;
use recite::Provenance;

use crate::args::{Cli, Linters};
use crate::cloud::Client;
use crate::run::{self, stdout_err};
use crate::{cloud, fsio};

/// How far ahead of the writing [`each_document`]'s readers may go: enough that every
/// thread has work while one slow file is read, few enough that what waits to be written
/// is a few megabytes, not the whole run's output.
const WINDOW: usize = 512;

/// How many files [`each_document`]'s readers claim and hand over at a time. One at a
/// time, the hand-over was a wake-up for every document, and on one thread it doubled
/// the system time of a run.
const BATCH: usize = 16;

/// Why the count of documents written cannot be poisoned: every critical section on it
/// compares, assigns or waits, and none of those panics. A poisoned lock would mean a
/// bug here, so it is not read through.
const UNPOISONED: &str = "the count of documents written is never locked across a panic";

/// One input, as [`each_document`] hands it over: bytes already in hand — standard
/// input, or a fetched link with where it came from — or a file to read.
pub(crate) enum Input<'inputs> {
    Bytes(
        &'inputs [u8],
        Option<PathBuf>,
        SourceFormat,
        Option<Provenance>,
    ),
    File(&'inputs Path),
}

/// Every input of a run, gathered by [`gather`] and written by [`each_document`].
pub(crate) struct Inputs<T> {
    /// What standard input and the links made, in path order.
    early: Vec<(String, T)>,
    /// The files, in the order they are written in, each with the linter that governs it.
    files: Vec<(String, PathBuf, Linter)>,
    failures: Vec<Failure>,
}

/// Everything about a run that can fail before its first document is written: standard
/// input and the links, which are read now, and the configuration governing each file.
/// `read` is handed standard input and each link, with the linter that governs it.
pub(crate) fn gather<T>(
    cli: &Cli,
    linters: &mut Linters,
    read: &impl Fn(&Linter, Input) -> Result<(String, T), ReciteError>,
) -> Result<Inputs<T>, ReciteError> {
    let mut early: Vec<(String, T)> = Vec::new();
    let mut failures: Vec<Failure> = Vec::new();

    if cli.stdin {
        let buf = fsio::read_stdin()?;
        let linter = linters.for_stdin()?;
        let fmt = cli.stdin_format()?;
        match read(&linter, Input::Bytes(&buf, None, fmt, None)) {
            Ok(item) => early.push(item),
            Err(e) => failures.push(run::failure("<stdin>".to_string(), e)),
        }
    }

    let (paths, links, not_links) = cloud::split_inputs(&cli.paths);
    failures.extend(not_links);
    if !links.is_empty() {
        // Remote documents are governed by the working directory's configuration, as
        // standard input is: a link has no directory to walk up from.
        let linter = linters.for_stdin()?;
        // Each source is behind its own `[connect]` flag, off by default.
        let (links, switched_off) = cloud::gate(links, linter.config());
        failures.extend(switched_off);
        let (fetched, unfetched) = if links.is_empty() {
            (Vec::new(), Vec::new())
        } else {
            let client = Client::from_environment(linter.config(), linters.environment())?;
            cloud::fetch(&client, &links)
        };
        failures.extend(unfetched);
        for f in fetched {
            let shown = f.path.display().to_string();
            let input = Input::Bytes(&f.bytes, Some(f.path.clone()), f.format, Some(f.provenance));
            match read(&linter, input) {
                Ok(item) => early.push(item),
                Err(e) => failures.push(run::failure(shown, e)),
            }
        }
    }
    early.sort_by(|a, b| a.0.cmp(&b.0));

    let (found, unreadable) = fsio::collect_files(&paths);
    failures.extend(unreadable);
    let mut files: Vec<(String, PathBuf, Linter)> = Vec::with_capacity(found.len());
    for p in found {
        let linter = linters.for_path(&p)?;
        files.push((p.display().to_string(), p, linter));
    }
    // In the order the output is written in, which is by the path as it is printed.
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(Inputs {
        early,
        files,
        failures,
    })
}

/// Read every file of `inputs` with `read`, and hand `emit` what each one made — and
/// what standard input and the links made — in the order of the paths `read` returns
/// with it. Returns every input that could not be read.
///
/// The files are read on the thread pool, in order, [`BATCH`] at a time, and written as
/// soon as every one before them has been: no reader waits for the others to finish.
/// None reads more than [`WINDOW`] files ahead of the last one written, so the run holds
/// that much output and never the whole of it.
pub(crate) fn each_document<T: Send>(
    inputs: Inputs<T>,
    read: impl Fn(&Linter, Input) -> Result<(String, T), ReciteError> + Sync,
    mut emit: impl FnMut((String, T)) -> io::Result<()>,
) -> Result<Vec<Failure>, ReciteError> {
    let Inputs {
        early,
        files,
        mut failures,
    } = inputs;
    let mut early = early.into_iter().peekable();

    // The next file to read; how many have been written, and a signal when that moves;
    // whether to stop, because the output is gone or a reader panicked.
    let next = AtomicUsize::new(0);
    let written = Mutex::new(0usize);
    let moved = Condvar::new();
    let stop = AtomicBool::new(false);
    let halt = || {
        // The lock orders the store against a reader's check of `stop` before it waits,
        // so the wake-up cannot be missed. Nothing reads or writes the count here, so
        // the lock is held as the `Result` it comes back as: a poisoned one serves as
        // well as a clean one, and this runs while a thread is unwinding, where a
        // second panic would abort the process.
        let _held = written.lock();
        stop.store(true, Ordering::SeqCst);
        moved.notify_all();
    };
    type Batch<T> = Vec<Result<(String, T), Failure>>;
    let (tx, rx) = mpsc::channel::<(usize, Batch<T>)>();

    let outcome = rayon::in_place_scope(|s| {
        for _ in 0..rayon::current_num_threads().min(files.len()) {
            let tx = tx.clone();
            let (files, next, written, moved, stop, read, halt) =
                (&files, &next, &written, &moved, &stop, &read, &halt);
            s.spawn(move |_| {
                // A reader that panics stops the others, so that the writer, waiting for
                // the file it was reading, is not left waiting for ever.
                let _guard = OnPanic(halt);
                loop {
                    let i = next.fetch_add(BATCH, Ordering::SeqCst);
                    if i >= files.len() {
                        break;
                    }
                    let mut done = written.lock().expect(UNPOISONED);
                    while i >= *done + WINDOW && !stop.load(Ordering::SeqCst) {
                        done = moved.wait(done).expect(UNPOISONED);
                    }
                    drop(done);
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let batch = files[i..(i + BATCH).min(files.len())]
                        .iter()
                        .map(|(shown, path, linter)| {
                            read(linter, Input::File(path))
                                .map_err(|e| run::failure(shown.clone(), e))
                        })
                        .collect();
                    if tx.send((i, batch)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);

        // The files are claimed in order, so the first one not yet written is always
        // being read by someone, and the writer always has something to wait for. A
        // writer that panics lets the readers go, as a reader that panics does.
        let _guard = OnPanic(&halt);
        let mut waiting: BTreeMap<usize, Batch<T>> = BTreeMap::new();
        let mut count = 0;
        let mut write = |item: (String, T)| -> io::Result<()> {
            while let Some(e) = early.next_if(|e| e.0 < item.0) {
                emit(e)?;
            }
            emit(item)
        };
        for (i, batch) in &rx {
            waiting.insert(i, batch);
            let before = count;
            while let Some(batch) = waiting.remove(&count) {
                count += batch.len();
                for r in batch {
                    match r {
                        Ok(item) => {
                            if let Err(e) = write(item) {
                                halt();
                                return Err(e);
                            }
                        }
                        Err(f) => failures.push(f),
                    }
                }
            }
            if count > before {
                *written.lock().expect(UNPOISONED) = count;
                moved.notify_all();
            }
        }
        Ok(())
    });
    outcome.map_err(stdout_err)?;
    for e in early {
        emit(e).map_err(stdout_err)?;
    }
    failures.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(failures)
}

/// Calls its function if it is dropped while the thread unwinds.
struct OnPanic<F: Fn()>(F);

impl<F: Fn()> Drop for OnPanic<F> {
    fn drop(&mut self) {
        if thread::panicking() {
            (self.0)();
        }
    }
}
