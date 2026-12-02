//! Stamp the commit this module was built from into the binary.
//!
//! "Which recite is this?" is exactly the question you want answered when a finding looks
//! wrong, and a deployed page can read neither `Cargo.toml` nor `git`. So the answer is
//! compiled in here, and the About dialog shows it. The linter is in this workspace, so
//! the commit that built the page *is* the commit that built the linter: one answer.

#![expect(
    clippy::disallowed_methods,
    reason = "a build script runs on the build machine, not in the browser"
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

fn main() {
    let root = workspace_root();
    // A commit changes HEAD; a commit on a checked-out branch changes what HEAD points
    // at. Watching both is what makes an incremental rebuild restamp.
    let git = root.join(".git");
    if git.is_dir() {
        println!("cargo:rerun-if-changed={}", git.join("HEAD").display());
        if let Some(r) = head_ref(&git) {
            println!("cargo:rerun-if-changed={}", git.join(r).display());
        }
    }
    // And re-run on every build, whatever else changed.
    //
    // Watching HEAD alone is not enough, and the gap is exactly the case the stamp
    // exists for: editing a tracked file changes neither `.git/HEAD` nor the ref it
    // points at, so cargo recompiles the crate and reuses this script's last output —
    // reporting a clean sha for a dirty tree. `-modified` would then appear only after a
    // commit or a clean build, which is when it matters least. A path that does not
    // exist cannot be stat'd, so cargo treats it as always dirty; the cost is the two
    // `git` subprocesses below.
    println!("cargo:rerun-if-changed=<always>");
    println!("cargo:rerun-if-env-changed=RECITE_SOURCE");
    println!("cargo:rustc-env=RECITE_SOURCE={}", describe(&root));
}

fn workspace_root() -> PathBuf {
    // CARGO_MANIFEST_DIR is crates/recite-wasm; the workspace is two levels up.
    PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets this"))
        .join("..")
        .join("..")
}

/// `ref: refs/heads/main` in `.git/HEAD`, as a path relative to `.git`.
fn head_ref(git: &Path) -> Option<String> {
    let head = fs::read_to_string(git.join("HEAD")).ok()?;
    Some(head.trim().strip_prefix("ref: ")?.to_string())
}

/// A short, human-readable origin: `a1b2c3d4e5f6`, or `a1b2c3d4e5f6-modified` when the
/// tree had uncommitted changes — which is worth saying out loud, because that is the
/// case where the commit does not describe what shipped.
///
/// A deployment from a tarball has no git at all and says so rather than guessing. An
/// explicit `RECITE_SOURCE` wins over everything, so a build system that knows better —
/// a release pipeline stamping a tag — can say so.
fn describe(root: &Path) -> String {
    if let Ok(given) = env::var("RECITE_SOURCE") {
        if !given.trim().is_empty() {
            return given;
        }
    }
    let git = |args: &[&str]| -> Option<String> {
        let out = Command::new("git")
            .current_dir(root)
            .args(args)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let Some(sha) = git(&["rev-parse", "--short=12", "HEAD"]).filter(|s| !s.is_empty()) else {
        return "unrecorded build".into();
    };
    match git(&["status", "--porcelain"]) {
        Some(s) if !s.is_empty() => format!("{sha}-modified"),
        _ => sha,
    }
}
