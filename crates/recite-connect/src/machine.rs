//! The sequences, as machines the host drives.
//!
//! Opening a document is several requests in an order — the metadata, perhaps the item
//! again for a fresh download URL, then the bytes — and walking a folder is many, with
//! paging, nesting, a cap on documents and a cap on depth. Every one of those decisions
//! is here, once. A host does only what a host can: make the request a machine asks for,
//! sleep the wait it asks for, and hand back what came of it.
//!
//! This is the shape the CourtListener lookup's browser half already has — requests out
//! as values, answers back in — rather than its terminal half's `CitationSource` port,
//! because a port is a synchronous call and the browser's `fetch` is not. One shape for
//! both hosts means one implementation: the command line drives these with `ureq` and a
//! `thread::sleep`, the page with `fetch` and a timer, and neither decides anything.
//!
//! Every machine is plain data (`Serialize`/`Deserialize`), so the page can hold one
//! between calls into the WebAssembly module, which keeps nothing between calls.

use std::mem;

use serde::{Deserialize, Serialize};

use recite::Provenance;

use crate::entry::{Entry, Kind, Place};
use crate::locator::Locator;
use crate::plan::{self, Refusal};
use crate::request::{self, Answer, Request};
use crate::{Backend, Hosts, Source};

/// What the host is to do next.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[must_use = "a step does nothing until the host carries it out"]
pub enum Step<T> {
    /// Make this request and feed the answer back.
    Send(Request),
    /// Wait `ms` — the service asked for a pause, within the machine's budget — then
    /// make this request and feed the answer back.
    Wait {
        /// How long to wait, in milliseconds: the pause the service asked for, never less
        /// than a second and never more than an hour.
        ms: u64,
        /// The request to make once the wait is over: the one that was throttled, again.
        request: Request,
    },
    /// Finished.
    Done(T),
    /// Finished, and not in the way that was asked for.
    Refused(Refusal),
}

/// A sequence a host can drive: feed it the answer to the request it last asked for.
pub trait Machine {
    /// What the sequence comes to when it is done: [`Opened`], [`Listed`] or [`Walked`].
    type Out;
    /// Take the answer to the request the last [`Step`] asked for, and say what to do
    /// next. An answer fed to a machine that has finished is refused as a
    /// [`Refusal::BadAnswer`] rather than read.
    fn feed(&mut self, answer: Answer) -> Step<Self::Out>;
}

/// The bounds every machine keeps. The host chooses them — the command line from its
/// configuration, the page from what a tab can hold — and the machine enforces them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    /// The largest document that will be downloaded: `[general] max_file_size`.
    pub max_bytes: u64,
    /// Whether this host reads a PDF. The page does; the command line does not.
    pub read_pdf: bool,
    /// The most a machine will wait out throttles in total before it gives up.
    pub max_wait_ms: u64,
    /// The most pages of one listing that will be read.
    pub max_pages: u32,
    /// The most documents a folder walk will collect.
    pub max_documents: usize,
    /// How deep a folder walk will go.
    pub max_depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_bytes: 64 * 1024 * 1024,
            read_pdf: false,
            max_wait_ms: 60_000,
            max_pages: 50,
            max_documents: 2_000,
            max_depth: 32,
        }
    }
}

/// The shortest pause a throttle is sat out for. `Retry-After: 0` is a real answer, and
/// without a floor it costs the budget nothing, so a service that kept giving it would be
/// asked again, at once, for ever. A second each bounds a machine to `max_wait_ms / 1000`
/// retries of one request, however the service answers.
const MIN_WAIT_MS: u64 = 1_000;

/// The throttle, once: a pause the service names is sat out while the budget lasts, and
/// anything else a status code means ends the machine.
fn throttled<T>(
    answer: &Answer,
    waited_ms: &mut u64,
    limits: &Limits,
    request: &Request,
) -> Option<Step<T>> {
    let Err(Refusal::Throttled { .. }) = plan::classify(answer) else {
        return None;
    };
    match request::retry_after(answer).map(|d| (d.as_millis() as u64).max(MIN_WAIT_MS)) {
        Some(ms) if *waited_ms + ms <= limits.max_wait_ms => {
            *waited_ms += ms;
            Some(Step::Wait {
                ms,
                request: request.clone(),
            })
        }
        wait_ms => Some(Step::Refused(Refusal::Throttled { wait_ms })),
    }
}

// ---------------------------------------------------------------------------
// Opening one document
// ---------------------------------------------------------------------------

/// What an [`Open`] came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "kebab-case")]
pub enum Opened {
    /// The bytes the host holds from the last request are this document.
    Document {
        /// The document's entry: as its metadata answered, where the sequence asked for
        /// that, and otherwise as it was given to [`Open::entry`].
        entry: Entry,
        /// The name to lint under: a Google Doc gains the `.docx` its export is.
        file_name: String,
        /// `Litigation/Matter 123/Brief.docx`: a report's `path`.
        display_path: String,
        /// Where a report says it came from. `fetched_at` is left for the host, which
        /// has the clock.
        provenance: Provenance,
    },
    /// The link named a folder: walk it or list it.
    Folder {
        /// The folder, for [`Walk::start`], or for [`List::start`] by its `place`.
        entry: Entry,
    },
    /// [`Open::describe`] stops here: what the link names, and nothing downloaded.
    Described {
        /// What the link names, as its metadata answered.
        entry: Entry,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum OpenStage {
    Metadata,
    Resolve,
    Download,
    Finished,
}

/// Open a document from a link or from an entry a listing gave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Open {
    hosts: Hosts,
    limits: Limits,
    stage: OpenStage,
    locator: Option<Locator>,
    entry: Option<Entry>,
    /// Stop once the link is described, downloading nothing.
    describe_only: bool,
    current: Option<Request>,
    waited_ms: u64,
}

impl Open {
    /// From a link: read what it names, then download it — or say it is a folder.
    pub fn link(locator: Locator, hosts: Hosts, limits: Limits) -> (Open, Step<Opened>) {
        Open::from_locator(locator, hosts, limits, /* describe_only= */ false)
    }

    /// From a link, as far as saying what it names: the picker's card, before the reader
    /// chooses to open it.
    pub fn describe(locator: Locator, hosts: Hosts, limits: Limits) -> (Open, Step<Opened>) {
        Open::from_locator(locator, hosts, limits, /* describe_only= */ true)
    }

    fn from_locator(
        locator: Locator,
        hosts: Hosts,
        limits: Limits,
        describe_only: bool,
    ) -> (Open, Step<Opened>) {
        let request = plan::metadata_request(&locator, &hosts);
        let m = Open {
            hosts,
            limits,
            stage: OpenStage::Metadata,
            locator: Some(locator),
            entry: None,
            describe_only,
            current: Some(request.clone()),
            waited_ms: 0,
        };
        (m, Step::Send(request))
    }

    /// From an entry a listing or a search gave. `refresh` reads its metadata afresh
    /// first — the current revision, for a report that says which one it read.
    ///
    /// A Microsoft entry is always read afresh: Graph's download URL lives about an hour
    /// and a listing can sit on screen, or a walk run, for longer.
    pub fn entry(
        entry: Entry,
        refresh: bool,
        hosts: Hosts,
        limits: Limits,
    ) -> (Open, Step<Opened>) {
        let mut m = Open {
            hosts,
            limits,
            stage: OpenStage::Resolve,
            locator: None,
            entry: None,
            describe_only: false,
            current: None,
            waited_ms: 0,
        };
        if entry.kind == Kind::Folder {
            m.stage = OpenStage::Finished;
            m.entry = Some(entry.clone());
            return (m, Step::Done(Opened::Folder { entry }));
        }
        let step = if refresh || entry.source.backend() == Backend::Microsoft {
            let request = plan::refresh_request(&entry, &m.hosts);
            m.entry = Some(entry);
            m.current = Some(request.clone());
            Step::Send(request)
        } else {
            m.entry = Some(entry);
            m.begin_download()
        };
        (m, step)
    }

    fn begin_download(&mut self) -> Step<Opened> {
        let entry = self.entry.as_ref().expect("an entry before a download");
        match plan::download_request(
            entry,
            &self.hosts,
            self.limits.max_bytes,
            self.limits.read_pdf,
        ) {
            Ok(request) => {
                self.stage = OpenStage::Download;
                self.current = Some(request.clone());
                Step::Send(request)
            }
            Err(r) => self.finish(Step::Refused(r)),
        }
    }

    fn finish(&mut self, step: Step<Opened>) -> Step<Opened> {
        self.stage = OpenStage::Finished;
        self.current = None;
        step
    }

    fn name(&self) -> String {
        self.entry
            .as_ref()
            .map(|e| e.name.clone())
            .unwrap_or_default()
    }
}

impl Machine for Open {
    type Out = Opened;

    fn feed(&mut self, answer: Answer) -> Step<Opened> {
        let Some(current) = self.current.clone() else {
            return Step::Refused(Refusal::BadAnswer {
                message: "an answer arrived for a sequence that had finished".into(),
            });
        };
        if let Some(step) = throttled(&answer, &mut self.waited_ms, &self.limits, &current) {
            return match step {
                Step::Refused(r) => self.finish(Step::Refused(r)),
                wait => wait,
            };
        }
        match self.stage {
            OpenStage::Metadata => {
                let locator = self.locator.as_ref().expect("a link to read");
                match plan::parse_metadata(locator, &answer) {
                    Err(r) => self.finish(Step::Refused(r)),
                    Ok(entry) if entry.kind == Kind::Folder => {
                        self.finish(Step::Done(Opened::Folder { entry }))
                    }
                    Ok(entry) if self.describe_only => {
                        self.finish(Step::Done(Opened::Described { entry }))
                    }
                    Ok(entry) => {
                        // Fresh from the source, download URL and all: no second look.
                        self.entry = Some(entry);
                        self.begin_download()
                    }
                }
            }
            OpenStage::Resolve => {
                let entry = self.entry.as_ref().expect("an entry to resolve");
                match plan::parse_resolved(entry, &answer) {
                    Ok(fresh) => {
                        self.entry = Some(fresh);
                        self.begin_download()
                    }
                    Err(r) => self.finish(Step::Refused(r)),
                }
            }
            OpenStage::Download => {
                if let Err(r) = plan::classify(&answer) {
                    let r = match r {
                        Refusal::ExportTooLarge { .. } => {
                            Refusal::ExportTooLarge { name: self.name() }
                        }
                        other => other,
                    };
                    return self.finish(Step::Refused(r));
                }
                let limit = self.limits.max_bytes;
                if answer.over_limit || answer.bytes_read.is_some_and(|n| n > limit) {
                    let name = self.name();
                    return self.finish(Step::Refused(Refusal::StoppedAtLimit { name, limit }));
                }
                let entry = self.entry.take().expect("an entry downloaded");
                let file_name = entry.file_name();
                let display_path = entry.display_path();
                let provenance = entry.provenance(None);
                self.finish(Step::Done(Opened::Document {
                    entry,
                    file_name,
                    display_path,
                    provenance,
                }))
            }
            OpenStage::Finished => Step::Refused(Refusal::BadAnswer {
                message: "an answer arrived for a sequence that had finished".into(),
            }),
        }
    }
}

// ---------------------------------------------------------------------------
// Listing one place
// ---------------------------------------------------------------------------

/// What a [`List`] came to: a place's contents, folders first, then by name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    /// Every entry on the pages read, folders first and then by name. One the answer
    /// gave no path takes the path the listing was started with.
    pub entries: Vec<Entry>,
    /// The listing ran past `max_pages` and the rest was not read.
    pub truncated: bool,
}

/// List one place, every page up to the limit: the picker's browse view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct List {
    hosts: Hosts,
    limits: Limits,
    place: Place,
    source: Source,
    /// The folders above what is listed, given to children the answer places nowhere.
    path: Vec<String>,
    entries: Vec<Entry>,
    current: Option<Request>,
    pages: u32,
    waited_ms: u64,
}

impl List {
    /// Start listing `place`: the machine, and its first step, which asks for the first
    /// page. `source` is the source the place is in, assumed for a Microsoft item whose
    /// drive does not say; `path` is where the entries listed are — the folders down to
    /// and including the one listed, top first — for any the answer places nowhere.
    pub fn start(
        place: Place,
        source: Source,
        path: Vec<String>,
        hosts: Hosts,
        limits: Limits,
    ) -> (List, Step<Listed>) {
        let request = plan::list_request(&place, &hosts);
        let m = List {
            hosts,
            limits,
            place,
            source,
            path,
            entries: Vec::new(),
            current: Some(request.clone()),
            pages: 0,
            waited_ms: 0,
        };
        (m, Step::Send(request))
    }
}

impl Machine for List {
    type Out = Listed;

    fn feed(&mut self, answer: Answer) -> Step<Listed> {
        let Some(current) = self.current.clone() else {
            return Step::Refused(Refusal::BadAnswer {
                message: "an answer arrived for a listing that had finished".into(),
            });
        };
        if let Some(step) = throttled(&answer, &mut self.waited_ms, &self.limits, &current) {
            if matches!(step, Step::Refused(_)) {
                self.current = None;
            }
            return step;
        }
        let listing = match plan::parse_entries(
            current.backend,
            self.source,
            Some(&self.place),
            &current.url,
            &answer,
        ) {
            Ok(l) => l,
            Err(r) => {
                self.current = None;
                return Step::Refused(r);
            }
        };
        self.pages += 1;
        for mut e in listing.entries {
            if e.path.is_empty() {
                e.path = self.path.clone();
            }
            self.entries.push(e);
        }
        match listing.next {
            Some(next) if self.pages < self.limits.max_pages => {
                self.current = Some(next.clone());
                Step::Send(next)
            }
            more => {
                self.current = None;
                let mut entries = mem::take(&mut self.entries);
                plan::sort_listing(&mut entries);
                Step::Done(Listed {
                    entries,
                    truncated: more.is_some(),
                })
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Walking a folder
// ---------------------------------------------------------------------------

/// Something a walk could not read, by where it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalkFailure {
    /// Where, as a path such as `Matter/Locked`: the folder that could not be listed, the
    /// one too deep to go into, or the folder walked, when it is the walk that stopped.
    pub path: String,
    /// What went wrong there: what the service answered, or which of the walk's limits
    /// was reached.
    pub refusal: Refusal,
}

/// What a [`Walk`] came to: every document of the kinds asked for, and what could not
/// be read — never silently, so a walk that stopped short never reads as a complete one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Walked {
    /// Every document found that this host reads ([`Kind::read_by`]), depth first, each
    /// with the path of folders it was found under.
    pub documents: Vec<Entry>,
    /// What could not be read, folder by folder, and why.
    pub failures: Vec<WalkFailure>,
    /// The walk passed `max_documents` and stopped; `documents` is not the whole folder,
    /// and a host should refuse the folder rather than lint part of it.
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Frame {
    place: Place,
    source: Source,
    /// The folders down to and including this one: its children's path.
    path: Vec<String>,
    depth: usize,
    request: Request,
    pages: u32,
}

impl Frame {
    fn display(&self) -> String {
        self.path.join("/")
    }
}

/// Walk a folder and everything under it, collecting every document this host reads
/// ([`Kind::read_by`]). The rest — a spreadsheet, or a PDF on the command line — is passed
/// over silently, as a directory walk on disk passes over it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Walk {
    hosts: Hosts,
    limits: Limits,
    /// The folder walked, by name and by path, for the failure a walk past
    /// `max_documents` ends with.
    root: String,
    root_path: String,
    frames: Vec<Frame>,
    documents: Vec<Entry>,
    failures: Vec<WalkFailure>,
    waited_ms: u64,
    finished: bool,
}

impl Walk {
    /// Start walking `folder`: the machine, and its first step. That asks for the
    /// folder's first page, unless the entry has no `place` to list, when the walk is
    /// done at once with one failure, saying it is not a folder.
    pub fn start(folder: &Entry, hosts: Hosts, limits: Limits) -> (Walk, Step<Walked>) {
        let mut path = folder.path.clone();
        if !folder.name.is_empty() {
            path.push(folder.name.clone());
        }
        let mut m = Walk {
            root: folder.name.clone(),
            root_path: path.join("/"),
            frames: Vec::new(),
            documents: Vec::new(),
            failures: Vec::new(),
            waited_ms: 0,
            finished: false,
            hosts,
            limits,
        };
        match &folder.place {
            Some(place) => {
                let request = plan::list_request(place, &m.hosts);
                m.frames.push(Frame {
                    place: place.clone(),
                    source: folder.source,
                    path,
                    depth: 0,
                    request,
                    pages: 0,
                });
            }
            None => m.failures.push(WalkFailure {
                path: folder.display_path(),
                refusal: Refusal::WrongKind {
                    name: folder.name.clone(),
                    wanted: "a folder".into(),
                },
            }),
        }
        let step = m.next();
        (m, step)
    }

    fn next(&mut self) -> Step<Walked> {
        if self.documents.len() > self.limits.max_documents {
            self.failures.push(WalkFailure {
                path: self.root_path.clone(),
                refusal: Refusal::TooMany {
                    name: self.root.clone(),
                    limit: self.limits.max_documents,
                },
            });
            return self.done(/* truncated= */ true);
        }
        match self.frames.last() {
            Some(top) => Step::Send(top.request.clone()),
            None => self.done(/* truncated= */ false),
        }
    }

    fn done(&mut self, truncated: bool) -> Step<Walked> {
        self.finished = true;
        self.frames.clear();
        Step::Done(Walked {
            documents: mem::take(&mut self.documents),
            failures: mem::take(&mut self.failures),
            truncated,
        })
    }
}

impl Machine for Walk {
    type Out = Walked;

    fn feed(&mut self, answer: Answer) -> Step<Walked> {
        if self.finished {
            return Step::Refused(Refusal::BadAnswer {
                message: "an answer arrived for a walk that had finished".into(),
            });
        }
        let Some(mut frame) = self.frames.pop() else {
            return self.done(/* truncated= */ false);
        };
        if let Some(step) = throttled(&answer, &mut self.waited_ms, &self.limits, &frame.request) {
            return match step {
                // A folder the service will not list for long enough is a failure of
                // that folder; the rest of the walk goes on.
                Step::Refused(refusal) => {
                    self.failures.push(WalkFailure {
                        path: frame.display(),
                        refusal,
                    });
                    self.next()
                }
                wait => {
                    self.frames.push(frame);
                    wait
                }
            };
        }
        let listing = match plan::parse_entries(
            frame.request.backend,
            frame.source,
            Some(&frame.place),
            &frame.request.url,
            &answer,
        ) {
            Ok(l) => l,
            Err(refusal) => {
                self.failures.push(WalkFailure {
                    path: frame.display(),
                    refusal,
                });
                return self.next();
            }
        };
        frame.pages += 1;
        let mut children = Vec::new();
        for mut child in listing.entries {
            if child.path.is_empty() {
                child.path = frame.path.clone();
            }
            if child.kind == Kind::Folder {
                children.push(child);
            } else if child.kind.read_by(self.limits.read_pdf) {
                self.documents.push(child);
            }
        }
        // The rest of this folder's pages, if any, go back on the stack under its
        // subfolders, which are walked first.
        match listing.next {
            Some(next) if frame.pages < self.limits.max_pages => {
                frame.request = next;
                self.frames.push(frame.clone());
            }
            Some(_) => self.failures.push(WalkFailure {
                path: frame.display(),
                refusal: Refusal::TooManyPages {
                    limit: self.limits.max_pages,
                },
            }),
            None => {}
        }
        for child in children.into_iter().rev() {
            let Some(place) = child.place.clone() else {
                continue;
            };
            if frame.depth + 1 >= self.limits.max_depth {
                self.failures.push(WalkFailure {
                    path: child.display_path(),
                    refusal: Refusal::TooDeep {
                        limit: self.limits.max_depth,
                    },
                });
                continue;
            }
            let mut path = child.path.clone();
            path.push(child.name.clone());
            let request = plan::list_request(&place, &self.hosts);
            self.frames.push(Frame {
                place,
                source: child.source,
                path,
                depth: frame.depth + 1,
                request,
                pages: 0,
            });
        }
        self.next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request;
    use std::fmt::Debug;

    const DOC: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

    /// A Drive file as Drive answers for one: a head revision for a file with bytes, and
    /// only a `version` for a Google Doc, which has no head revision.
    fn file(id: &str, name: &str, mime: &str, size: Option<u64>) -> String {
        let size = size
            .map(|s| format!(r#","size":"{s}""#))
            .unwrap_or_default();
        let revision = if mime.starts_with("application/vnd.google-apps.") {
            r#","version":"7""#.to_string()
        } else {
            format!(r#","headRevisionId":"r-{id}""#)
        };
        format!(r#"{{"id":"{id}","name":"{name}","mimeType":"{mime}"{size}{revision}}}"#)
    }
    fn folder(id: &str, name: &str) -> String {
        file(id, name, "application/vnd.google-apps.folder", None)
    }
    fn page(files: &[String], next: Option<&str>) -> Answer {
        let next = next
            .map(|t| format!(r#""nextPageToken":"{t}","#))
            .unwrap_or_default();
        Answer::ok(format!(r#"{{{next}"files":[{}]}}"#, files.join(",")))
    }
    fn bytes(n: u64) -> Answer {
        Answer {
            status: 200,
            bytes_read: Some(n),
            ..Answer::default()
        }
    }
    fn throttle(secs: &str) -> Answer {
        Answer {
            status: 429,
            retry_after: Some(secs.into()),
            ..Answer::default()
        }
    }
    fn send<T: Debug>(s: Step<T>) -> Request {
        match s {
            Step::Send(r) => r,
            other => panic!("expected a request, got {other:?}"),
        }
    }
    fn gdoc_link() -> Locator {
        Locator::parse("https://docs.google.com/document/d/1234567890abc/edit").unwrap()
    }

    #[test]
    fn a_link_is_read_then_downloaded_and_the_bytes_are_the_document() {
        let (mut m, s) = Open::link(gdoc_link(), Hosts::default(), Limits::default());
        assert!(send(s)
            .url
            .contains("/drive/v3/files/1234567890abc?fields="));
        let s = m.feed(Answer::ok(file(
            "1234567890abc",
            "Motion",
            "application/vnd.google-apps.document",
            None,
        )));
        let dl = send(s);
        assert!(dl.url.contains("/export?mimeType=") && dl.binary && dl.bearer);
        match m.feed(bytes(4096)) {
            Step::Done(Opened::Document {
                file_name, entry, ..
            }) => {
                assert_eq!(file_name, "Motion.docx");
                assert_eq!(entry.revision.as_deref(), Some("7"), "a Doc's version");
            }
            other => panic!("{other:?}"),
        }
        // Anything after the end is refused, not reinterpreted.
        assert!(matches!(
            m.feed(bytes(1)),
            Step::Refused(Refusal::BadAnswer { .. })
        ));
    }

    #[test]
    fn describing_a_link_downloads_nothing_and_a_folder_link_says_so() {
        let (mut m, _) = Open::describe(gdoc_link(), Hosts::default(), Limits::default());
        assert!(matches!(
            m.feed(Answer::ok(file(
                "1234567890abc",
                "Brief.docx",
                DOC,
                Some(9)
            ))),
            Step::Done(Opened::Described { .. })
        ));
        let (mut m, _) = Open::link(gdoc_link(), Hosts::default(), Limits::default());
        assert!(matches!(
            m.feed(Answer::ok(folder("1234567890abc", "Matter 123"))),
            Step::Done(Opened::Folder { .. })
        ));
    }

    #[test]
    fn size_is_refused_before_the_download_and_while_reading_it() {
        let limits = Limits {
            max_bytes: 100,
            ..Limits::default()
        };
        let (mut m, _) = Open::link(gdoc_link(), Hosts::default(), limits);
        assert!(matches!(
            m.feed(Answer::ok(file(
                "1234567890abc",
                "big.docx",
                DOC,
                Some(500)
            ))),
            Step::Refused(Refusal::TooLarge { size: 500, .. })
        ));
        // No size in advance: found out by reading, from either signal the host gives.
        for answer in [
            bytes(101),
            Answer {
                status: 200,
                over_limit: true,
                ..Answer::default()
            },
        ] {
            let (mut m, _) = Open::link(gdoc_link(), Hosts::default(), limits);
            let _ = send(m.feed(Answer::ok(file(
                "1234567890abc",
                "Doc",
                "application/vnd.google-apps.document",
                None,
            ))));
            assert_eq!(
                m.feed(answer),
                Step::Refused(Refusal::StoppedAtLimit {
                    name: "Doc".into(),
                    limit: 100
                })
            );
        }
    }

    #[test]
    fn a_throttle_is_waited_out_within_the_budget_and_refused_past_it() {
        let limits = Limits {
            max_wait_ms: 30_000,
            ..Limits::default()
        };
        let (mut m, s) = Open::link(gdoc_link(), Hosts::default(), limits);
        let first = send(s);
        match m.feed(throttle("20")) {
            Step::Wait { ms, request } => assert_eq!((ms, request), (20_000, first)),
            other => panic!("{other:?}"),
        }
        // 20 s spent; another 20 s is past the 30 s budget.
        assert_eq!(
            m.feed(throttle("20")),
            Step::Refused(Refusal::Throttled {
                wait_ms: Some(20_000)
            })
        );
        // A throttle that names no wait is not waited on blind.
        let (mut m, _) = Open::link(gdoc_link(), Hosts::default(), limits);
        assert_eq!(
            m.feed(Answer {
                status: 429,
                ..Answer::default()
            }),
            Step::Refused(Refusal::Throttled { wait_ms: None })
        );
    }

    #[test]
    fn a_throttle_that_asks_for_no_wait_still_ends() {
        let limits = Limits {
            max_wait_ms: 5_000,
            ..Limits::default()
        };
        let (mut m, _) = Open::link(gdoc_link(), Hosts::default(), limits);
        let mut waits = 0;
        loop {
            match m.feed(throttle("0")) {
                Step::Wait { ms, .. } => {
                    assert_eq!(ms, MIN_WAIT_MS, "never a zero wait");
                    waits += 1;
                    assert!(waits <= 5, "the budget bounds the retries");
                }
                Step::Refused(Refusal::Throttled { .. }) => break,
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(waits, 5);
    }

    #[test]
    fn an_entry_is_downloaded_directly_unless_it_is_microsofts_or_refreshed() {
        let g = Entry {
            source: Source::GoogleDrive,
            id: "g1".into(),
            drive_id: None,
            name: "Brief.docx".into(),
            path: vec!["Matter".into()],
            kind: Kind::Docx,
            mime: DOC.into(),
            size: Some(10),
            modified: None,
            modified_by: None,
            web_url: None,
            revision: Some("old".into()),
            place: None,
            google_doc: false,
            download_url: None,
        };
        let (_, s) = Open::entry(g.clone(), false, Hosts::default(), Limits::default());
        assert!(send(s).binary, "Google: straight to the bytes");
        let (mut m, s) = Open::entry(g.clone(), true, Hosts::default(), Limits::default());
        assert!(
            send(s).url.contains("/drive/v3/files/g1?fields="),
            "refresh reads the metadata first"
        );
        let dl = send(m.feed(Answer::ok(file("g1", "Brief.docx", DOC, Some(10)))));
        assert!(dl.binary);
        match m.feed(bytes(10)) {
            Step::Done(Opened::Document { entry, .. }) => {
                assert_eq!(
                    entry.revision.as_deref(),
                    Some("r-g1"),
                    "the fresh revision"
                );
                assert_eq!(
                    entry.path,
                    vec!["Matter".to_string()],
                    "the listing's path is kept"
                );
            }
            other => panic!("{other:?}"),
        }
        // A Microsoft row is always read again, whatever download URL it carries.
        let ms = Entry {
            source: Source::SharePoint,
            drive_id: Some("d".into()),
            download_url: Some("https://contoso.sharepoint.com/old?tempauth=stale".into()),
            ..g
        };
        let (mut m, s) = Open::entry(
            ms,
            /* refresh= */ false,
            Hosts::default(),
            Limits::default(),
        );
        assert!(send(s).url.ends_with("/drives/d/items/g1"));
        let dl = send(m.feed(Answer::ok(
            r#"{"id":"g1","name":"Brief.docx","size":10,"file":{},"parentReference":{"driveId":"d"},"@microsoft.graph.downloadUrl":"https://contoso.sharepoint.com/new?tempauth=fresh"}"#,
        )));
        assert!(dl.url.ends_with("tempauth=fresh") && !dl.bearer);
    }

    #[test]
    fn a_listing_reads_every_page_up_to_the_limit_and_sorts() {
        let place = Place::GoogleFolder { id: "f".into() };
        let limits = Limits {
            max_pages: 2,
            ..Limits::default()
        };
        let (mut m, s) = List::start(
            place,
            Source::GoogleDrive,
            vec!["Matter".into()],
            Hosts::default(),
            limits,
        );
        let _ = send(s);
        let next = send(m.feed(page(&[file("b", "b.docx", DOC, None)], Some("t2"))));
        assert!(next.url.ends_with("&pageToken=t2"));
        match m.feed(page(
            &[folder("z", "Zeta"), file("a", "a.docx", DOC, None)],
            Some("t3"),
        )) {
            Step::Done(Listed { entries, truncated }) => {
                let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
                assert_eq!(names, vec!["Zeta", "a.docx", "b.docx"]);
                assert!(truncated, "a third page existed and was not read");
                assert!(entries.iter().all(|e| e.path == vec!["Matter".to_string()]));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_walk_goes_depth_first_and_keeps_going_past_a_folder_it_cannot_read() {
        let root = Entry {
            source: Source::GoogleDrive,
            id: "root".into(),
            drive_id: None,
            name: "Matter".into(),
            path: Vec::new(),
            kind: Kind::Folder,
            mime: String::new(),
            size: None,
            modified: None,
            modified_by: None,
            web_url: None,
            revision: None,
            place: Some(Place::GoogleFolder { id: "root".into() }),
            google_doc: false,
            download_url: None,
        };
        let (mut m, s) = Walk::start(&root, Hosts::default(), Limits::default());
        assert!(send(s)
            .url
            .contains(&request::percent_encode("'root' in parents")));
        // root: a doc, a PDF (not read here), two folders.
        let s = m.feed(page(
            &[
                file("d1", "a.docx", DOC, None),
                file("p", "order.pdf", "application/pdf", None),
                folder("locked", "Locked"),
                folder("sub", "Research"),
            ],
            None,
        ));
        // Subfolders in listing order: Locked first.
        assert!(send(s)
            .url
            .contains(&request::percent_encode("'locked' in parents")));
        let s = m.feed(Answer {
            status: 403,
            ..Answer::default()
        });
        assert!(send(s)
            .url
            .contains(&request::percent_encode("'sub' in parents")));
        match m.feed(page(&[file("d2", "b.docx", DOC, None)], None)) {
            Step::Done(Walked {
                documents,
                failures,
                truncated,
            }) => {
                let paths: Vec<String> = documents.iter().map(|d| d.display_path()).collect();
                assert_eq!(paths, vec!["Matter/a.docx", "Matter/Research/b.docx"]);
                assert_eq!(failures.len(), 1);
                assert_eq!(failures[0].path, "Matter/Locked");
                assert_eq!(failures[0].refusal, Refusal::NoAccess);
                assert!(!truncated);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_walk_reports_its_caps_instead_of_stopping_silently() {
        let mut root = Entry {
            source: Source::GoogleDrive,
            id: "root".into(),
            drive_id: None,
            name: "Drive".into(),
            path: Vec::new(),
            kind: Kind::Folder,
            mime: String::new(),
            size: None,
            modified: None,
            modified_by: None,
            web_url: None,
            revision: None,
            place: Some(Place::GoogleFolder { id: "root".into() }),
            google_doc: false,
            download_url: None,
        };
        // Depth: a subfolder at the limit is a failure by its path.
        let limits = Limits {
            max_depth: 1,
            ..Limits::default()
        };
        let (mut m, _) = Walk::start(&root, Hosts::default(), limits);
        match m.feed(page(&[folder("deep", "Deep")], None)) {
            Step::Done(w) => {
                assert_eq!(w.failures[0].path, "Drive/Deep");
                assert_eq!(w.failures[0].refusal, Refusal::TooDeep { limit: 1 });
            }
            other => panic!("{other:?}"),
        }
        // Documents: past the cap the walk ends at once, and says the folder is too big,
        // without listing the next page.
        let limits = Limits {
            max_documents: 1,
            ..Limits::default()
        };
        let (mut m, _) = Walk::start(&root, Hosts::default(), limits);
        match m.feed(page(
            &[
                file("a", "a.docx", DOC, None),
                file("b", "b.docx", DOC, None),
            ],
            Some("more"),
        )) {
            Step::Done(w) => {
                assert!(w.truncated);
                assert_eq!(
                    w.failures.last().unwrap().refusal,
                    Refusal::TooMany {
                        name: "Drive".into(),
                        limit: 1
                    }
                );
            }
            other => panic!("{other:?}"),
        }
        // Pages: a folder past the page cap is reported, not dropped.
        let limits = Limits {
            max_pages: 1,
            ..Limits::default()
        };
        let (mut m, _) = Walk::start(&root, Hosts::default(), limits);
        match m.feed(page(&[file("a", "a.docx", DOC, None)], Some("more"))) {
            Step::Done(w) => assert_eq!(w.failures[0].refusal, Refusal::TooManyPages { limit: 1 }),
            other => panic!("{other:?}"),
        }
        // Not a folder at all.
        root.place = None;
        let (_, s) = Walk::start(&root, Hosts::default(), Limits::default());
        assert!(matches!(s, Step::Done(Walked { ref failures, .. }) if failures.len() == 1));
    }

    #[test]
    fn a_machine_survives_a_round_trip_through_json() {
        let (m, _) = Open::link(gdoc_link(), Hosts::default(), Limits::default());
        let back: Open = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(back, m);
        let limits: Limits = serde_json::from_str(r#"{"max_bytes":5,"read_pdf":true}"#).unwrap();
        assert_eq!(
            (limits.max_bytes, limits.read_pdf, limits.max_pages),
            (5, true, 50)
        );
    }
}
