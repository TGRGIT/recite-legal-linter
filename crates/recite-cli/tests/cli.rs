//! End-to-end tests of the command line interface: exit codes, output formats, rule
//! selection, configuration discovery, and error handling.

#![expect(
    clippy::disallowed_methods,
    reason = "drives the built binary as a subprocess over real files, which is the point of it"
)]

use std::fs::{self, Permissions};
use std::io::Write;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic;
use std::thread;
use std::time::{Duration, Instant};

use lookup::{Reply, BRIEF};

use recite_testkit::{DocxBuilder, TempDir};

#[cfg(unix)]
use std::os::unix;

const BIN: &str = env!("CARGO_BIN_EXE_recite");

/// Strip everything that would take a test online.
///
/// A developer who followed the README and exported `COURT_LISTENER_API_KEY` would
/// otherwise have the whole suite verifying citations against the real API — slow,
/// rate-limited, and answers no assertion here expects. Proxy variables go too, so a
/// machine behind one cannot redirect the stand-in server's traffic.
fn offline(cmd: &mut Command) -> &mut Command {
    cmd.env("NO_COLOR", "1")
        .env_remove("COURT_LISTENER_API_KEY")
        .env_remove("COURT_LISTENER_URL")
        .env_remove("RECITE_GOOGLE_TOKEN")
        .env_remove("RECITE_MS_TOKEN")
        .env_remove("RECITE_GOOGLE_API_URL")
        .env_remove("RECITE_MS_GRAPH_URL")
        .env_remove("HTTP_PROXY")
        .env_remove("HTTPS_PROXY")
        .env_remove("http_proxy")
        .env_remove("https_proxy")
        .env_remove("ALL_PROXY")
        .env_remove("all_proxy")
}

/// The binary, with `args`, kept offline; the caller adds a working directory, an
/// environment or a pipe before running it.
fn command(args: &[&str]) -> Command {
    let mut cmd = Command::new(BIN);
    offline(cmd.args(args));
    cmd
}

fn recite(args: &[&str]) -> Output {
    command(args).output().expect("run recite")
}

fn with_stdin(args: &[&str], input: &str) -> Output {
    let mut child = command(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn recite");
    child
        .stdin
        .as_mut()
        .expect("stdin was piped")
        .write_all(input.as_bytes())
        .expect("write to recite's stdin");
    child.wait_with_output().expect("wait")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// Standard output, as the JSON `--format json` promises it is.
fn json(o: &Output) -> serde_json::Value {
    serde_json::from_str(&stdout(o)).expect("valid JSON")
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

fn fixture(dir: &TempDir, name: &str, body: &str) -> String {
    dir.write(name, body).display().to_string()
}

/// A `brief.txt` with `text` in a directory of its own; the directory lives as long as
/// the first element does.
fn brief(text: &str) -> (TempDir, String) {
    let d = TempDir::new("brief");
    let p = fixture(&d, "brief.txt", text);
    (d, p)
}

// ---------------------------------------------------------------------------
// Exit codes
// ---------------------------------------------------------------------------

#[test]
fn clean_document_exits_zero() {
    let (_d, p) = brief("Roe v. Wade, 410 U.S. 113, 164 (1973).\n");
    let o = recite(&[&p]);
    assert_eq!(code(&o), 0, "{}", stdout(&o));
    assert!(stdout(&o).contains("clean:"), "{}", stdout(&o));
}

#[test]
fn errors_exit_one() {
    let (_d, p) = brief("Roe v. Wade, 410 U.S. 113, 98 (1973).\n");
    let o = recite(&[&p]);
    assert_eq!(code(&o), 1);
    assert!(stdout(&o).contains("pincite-before-first-page"));
}

#[test]
fn warnings_alone_exit_zero_unless_asked() {
    let (_d, p) = brief("Doe v. Roe, 400 F.2d 100 (7th Cir. 2005).\n");
    let o = recite(&[&p]);
    assert_eq!(code(&o), 0, "{}", stdout(&o));
    assert!(stdout(&o).contains("reporter-series-year"));

    let o = recite(&["-W", &p]);
    assert_eq!(code(&o), 1);
}

#[test]
fn no_warnings_suppresses_them() {
    let (_d, p) = brief("Doe v. Roe, 400 F.2d 100 (7th Cir. 2005).\n");
    let o = recite(&["--no-warnings", &p]);
    assert!(
        !stdout(&o).contains("reporter-series-year"),
        "{}",
        stdout(&o)
    );
    assert_eq!(code(&o), 0);
}

#[test]
fn a_missing_file_is_a_tool_error() {
    let o = recite(&["/nonexistent/path/brief.docx"]);
    assert_eq!(code(&o), 2);
    assert!(String::from_utf8_lossy(&o.stderr).contains("brief.docx"));
}

#[test]
fn no_input_is_a_tool_error() {
    let o = recite(&[]);
    assert_eq!(code(&o), 2);
    assert!(String::from_utf8_lossy(&o.stderr).contains("no input"));
}

// ---------------------------------------------------------------------------
// Formats
// ---------------------------------------------------------------------------

#[test]
fn json_output_is_valid_and_structured() {
    let (_d, p) = brief("Doe v. Roe, 400 F.2d 100 (S.D.N.Y. 2005).\n");
    let o = recite(&["--format", "json", &p]);
    let v = json(&o);
    assert!(v["summary"]["errors"].as_u64().unwrap() >= 1);
    assert_eq!(v["files"].as_array().unwrap().len(), 1);
    let diags = v["files"][0]["diagnostics"].as_array().unwrap();
    assert!(!diags.is_empty());
    let d0 = &diags[0];
    for key in [
        "rule",
        "severity",
        "message",
        "schema_rule",
        "location",
        "snippet",
    ] {
        assert!(!d0[key].is_null(), "missing {key} in {d0}");
    }
    assert!(d0["schema_rule"].as_str().unwrap().starts_with("ALWD"));
    assert!(d0["location"]["line"].as_u64().is_some());
}

#[test]
fn github_output_is_annotation_syntax() {
    let (_d, p) = brief("Roe v. Wade, 410 U.S. 113, 98 (1973).\n");
    let o = recite(&["--format", "github", &p]);
    let out = stdout(&o);
    assert!(out.starts_with("::error file="), "{out}");
    assert!(out.contains("line=1"), "{out}");
    assert!(out.contains("title=pincite-before-first-page"), "{out}");
}

#[test]
fn unknown_format_is_rejected() {
    let o = recite(&["--format", "xml", "--stdin"]);
    assert_eq!(code(&o), 2);
    assert!(String::from_utf8_lossy(&o.stderr).contains("xml"));
}

// ---------------------------------------------------------------------------
// stdin
// ---------------------------------------------------------------------------

#[test]
fn reads_from_stdin() {
    let o = with_stdin(
        &["--stdin", "--color", "never"],
        "Roe v. Wade, 410 U.S. 113, 98 (1973).\n",
    );
    assert_eq!(code(&o), 1);
    assert!(stdout(&o).contains("pincite-before-first-page"));
}

#[test]
fn reads_markdown_from_stdin() {
    let o = with_stdin(
        &["--stdin", "--stdin-format", "md", "--color", "never"],
        "Roe v. Wade, 410 U.S. 113, 164 (1973).\n",
    );
    assert!(
        stdout(&o).contains("case-name-not-italic"),
        "{}",
        stdout(&o)
    );
}

// ---------------------------------------------------------------------------
// Rule selection
// ---------------------------------------------------------------------------

#[test]
fn only_restricts_the_rule_set() {
    let (_d, p) = brief("Doe v. Roe, 400 F.2d 100, 105 (S.D.N.Y. 2005).\n");
    let all = stdout(&recite(&[&p]));
    assert!(all.contains("reporter-series-year") && all.contains("reporter-court-mismatch"));

    let only = stdout(&recite(&["--only", "reporter-court-mismatch", &p]));
    assert!(only.contains("reporter-court-mismatch"));
    assert!(!only.contains("reporter-series-year"), "{only}");
}

#[test]
fn ignore_suppresses_rules() {
    let (_d, p) = brief("Doe v. Roe, 400 F.2d 100, 105 (S.D.N.Y. 2005).\n");
    let out = stdout(&recite(&[
        "--ignore",
        "reporter-series-year,reporter-court-mismatch",
        &p,
    ]));
    assert!(!out.contains("reporter-series-year"), "{out}");
    assert!(!out.contains("reporter-court-mismatch"), "{out}");
}

#[test]
fn unknown_rule_names_are_rejected() {
    let o = recite(&["--only", "no-such-rule", "--stdin"]);
    assert_eq!(code(&o), 2);
    assert!(String::from_utf8_lossy(&o.stderr).contains("no-such-rule"));
}

// ---------------------------------------------------------------------------
// Documentation commands
// ---------------------------------------------------------------------------

#[test]
fn list_rules_prints_the_whole_table() {
    let o = recite(&["--list-rules", "--no-config"]);
    assert_eq!(code(&o), 0);
    let out = stdout(&o);
    assert!(out.contains("reporter-series-year"));
    assert!(out.contains("pincite-before-first-page"));
    assert!(out.contains("19.4(a)"), "{out}");
}

#[test]
fn list_rules_as_json_carries_the_mapping() {
    let o = recite(&["--list-rules", "--format", "json", "--no-config"]);
    let v = json(&o);
    let rules = v["rules"].as_array().unwrap();
    assert!(rules.len() >= 50);
    for r in rules {
        assert!(!r["schema_rule"].as_str().unwrap().is_empty());
        assert!(!r["topic"].as_str().unwrap().is_empty());
        assert!(!r["incorrect"].as_array().unwrap().is_empty());
    }
}

#[test]
fn the_readme_counts_its_own_rules_correctly() {
    // The README quotes two rule counts. Adding a rule leaves them behind silently, and a
    // tool whose pitch is that it counts carefully should not miscount itself.
    let count = |schema: &str| {
        let o = recite(&[
            "--list-rules",
            "--format",
            "json",
            "--schema",
            schema,
            "--no-config",
        ]);
        let v = json(&o);
        v["rules"].as_array().unwrap().len()
    };
    let readme = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../README.md"))
        .expect("README.md");
    let readme: String = readme.split_whitespace().collect::<Vec<_>>().join(" ");
    for claim in [
        format!("--schema mcgill` prints {} rules", count("mcgill")),
        format!("--schema alwd` prints {},", count("alwd")),
    ] {
        assert!(readme.contains(&claim), "README does not say: {claim}");
    }
}

#[test]
fn list_rules_under_bluebook_shows_bluebook_numbers() {
    let o = recite(&[
        "--list-rules",
        "--format",
        "json",
        "--schema",
        "bluebook",
        "--no-config",
    ]);
    let v = json(&o);
    let r = v["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "pincite-before-first-page")
        .unwrap();
    assert!(r["schema_rule"].as_str().unwrap().contains("R3.2"), "{r}");
    let elision = v["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "usc-date-parenthetical")
        .unwrap();
    assert_eq!(elision["default_severity"], "warning");
}

#[test]
fn explain_describes_one_rule() {
    let o = recite(&["--explain", "reporter-series-year", "--no-config"]);
    assert_eq!(code(&o), 0);
    let out = stdout(&o);
    assert!(out.contains("reporter-series-year"));
    assert!(out.contains("ALWD"));
    assert!(out.contains("F.2d"));
    assert!(out.contains("[severity]"));
}

#[test]
fn explain_an_unknown_rule_suggests_alternatives() {
    let o = recite(&["--explain", "series"]);
    assert_eq!(code(&o), 2);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("reporter-series-year"), "{err}");
}

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

#[test]
fn config_is_discovered_by_walking_up() {
    let d = TempDir::new("discover");
    d.write(
        "recite.toml",
        "[severity]\n\"reporter-series-year\" = \"off\"\n",
    );
    let p = d.write(
        "sub/dir/brief.txt",
        "Doe v. Roe, 400 F.2d 100 (7th Cir. 2005).\n",
    );
    let out = stdout(&recite(&[&p.display().to_string()]));
    assert!(!out.contains("reporter-series-year"), "{out}");

    let out = stdout(&recite(&["--no-config", &p.display().to_string()]));
    assert!(out.contains("reporter-series-year"), "{out}");
}

#[test]
fn explicit_config_promotes_a_warning_to_an_error() {
    let d = TempDir::new("promote");
    let cfg = d.write(
        "house-style.toml",
        "[severity]\n\"reporter-series-year\" = \"error\"\n",
    );
    let p = fixture(
        &d,
        "brief.txt",
        "Doe v. Roe, 400 F.2d 100 (7th Cir. 2005).\n",
    );
    let o = recite(&["-c", &cfg.display().to_string(), &p]);
    assert_eq!(code(&o), 1);
    assert!(
        stdout(&o).contains("error[reporter-series-year]"),
        "{}",
        stdout(&o)
    );
}

#[test]
fn a_broken_config_is_reported_clearly() {
    let d = TempDir::new("badcfg");
    let cfg = d.write("bad.toml", "[severity]\n\"no-such-rule\" = \"error\"\n");
    let p = fixture(&d, "brief.txt", "text\n");
    let o = recite(&["-c", &cfg.display().to_string(), &p]);
    assert_eq!(code(&o), 2);
    assert!(String::from_utf8_lossy(&o.stderr).contains("no-such-rule"));
}

#[test]
fn licenses_prints_the_notices_for_the_data_recite_redistributes() {
    // reporters-db and courts-db are BSD-2-Clause, and clause 2 asks a binary
    // redistribution to reproduce the notice with the distribution. The tables are
    // compiled into this binary, so the notice has to be reachable from it.
    let out = stdout(&recite(&["--licenses"]));
    assert!(out.contains("reporters-db"), "{out}");
    assert!(out.contains("courts-db"), "{out}");
    assert!(
        out.contains("Copyright (c) 2014, Free Law Project"),
        "{out}"
    );
    assert!(
        out.contains("Copyright (c) 2020, Free Law Project"),
        "{out}"
    );
    assert!(out.contains("MIT"), "{out}");
    assert!(out.contains("Apache"), "{out}");
}

#[test]
fn a_reporter_spelled_without_its_periods_is_read_and_corrected() {
    let (_d, p) = brief("Smith v. Jones, 291 AD2d 298, 300 (2002).\n");
    let out = stdout(&recite(&["--no-config", &p]));
    // Found at all — the citation used to vanish from the parse — and corrected.
    assert!(out.contains("reporter-spacing"), "{out}");
    assert!(out.contains("A.D.2d"), "{out}");
}

#[test]
fn an_old_name_for_a_reporter_names_the_reporter() {
    let (_d, p) = brief("Smith v. Jones, 10 Atl. Rep. 39, 41 (Pa. 1887).\n");
    let out = stdout(&recite(&["--no-config", &p]));
    assert!(out.contains("reporter-nonstandard-name"), "{out}");
    assert!(!out.contains("reporter-unknown"), "{out}");
}

#[test]
fn a_reporter_only_the_imported_table_has_draws_no_findings() {
    let d = TempDir::new("imported");
    // `A.L.R.` is not in ALWD Appendix 1. recite recognises it from reporters-db, and
    // says nothing about it: nothing in that database vouches for its ALWD form, the
    // courts that report to it, or when it began.
    let p = fixture(
        &d,
        "brief.txt",
        "Smith v. Jones, 126 A.L.R. 1121, 1125 (1940).\n",
    );
    let out = stdout(&recite(&["--no-config", &p]));
    assert!(out.contains("clean:"), "{out}");
}

#[test]
fn a_record_citation_is_not_read_as_a_case() {
    let (_d, p) = brief("Ex parte King, 17 Id. 115 and 05 Fajardo Dep. at 12 and 97 Civ. 4335.\n");
    let out = stdout(&recite(&["--no-config", &p]));
    assert!(!out.contains("reporter-unknown"), "{out}");
}

#[test]
fn a_neutral_citation_is_read_as_one() {
    let (_d, p) = brief("State v. Doe, 2020-Ohio-6898, and In re X, 2012 UT App 180.\n");
    let out = stdout(&recite(&["--no-config", "--format", "json", &p]));
    assert!(
        out.contains("\"citations\": 2") || out.contains("\"citations\":2"),
        "{out}"
    );
}

#[test]
fn user_reporters_extend_the_table() {
    // A reporter neither the ALWD table nor the imported Free Law Project one carries, so
    // the test exercises the user's own extension rather than a gap that has since closed.
    let d = TempDir::new("extend");
    let p = fixture(&d, "brief.txt", "Doe v. Roe, 100 Zq.2d 1, 5 (1983).\n");
    let out = stdout(&recite(&["--no-config", &p]));
    assert!(out.contains("reporter-unknown"), "{out}");

    let cfg = d.write(
        "with-reporter.toml",
        r#"
[[reporters]]
abbrev = "Zq.2d"
name = "Zamunda Reports, Second Series"
family = "zq"
series = 2
start = 1939
court_classes = ["state-high"]
implies_court = "Wash."
"#,
    );
    let out = stdout(&recite(&["-c", &cfg.display().to_string(), &p]));
    assert!(!out.contains("reporter-unknown"), "{out}");
    assert!(out.contains("clean:"), "{out}");
}

#[test]
fn bluebook_schema_changes_the_rule_labels() {
    let d = TempDir::new("bb");
    // ALWD 21.2(f) makes the publication date optional, so the ALWD profile is silent
    // and the Bluebook profile reports it.
    let p = fixture(&d, "brief.txt", "See 42 U.S.C. \u{a7} 1983 (2018).\n");
    let alwd = stdout(&recite(&["--no-config", &p]));
    assert!(!alwd.contains("usc-date-parenthetical"), "{alwd}");

    let bb = stdout(&recite(&["--no-config", "--schema", "bluebook", &p]));
    assert!(bb.contains("usc-date-parenthetical"), "{bb}");
}

// ---------------------------------------------------------------------------
// Files and directories
// ---------------------------------------------------------------------------

#[test]
fn lints_a_directory_recursively() {
    let d = TempDir::new("dir");
    d.write("a.txt", "Roe v. Wade, 410 U.S. 113, 98 (1973).\n");
    d.write("sub/b.md", "Roe v. Wade, 410 U.S. 113, 97 (1973).\n");
    d.write("ignored.pdf", "not linted");
    d.write("~$temp.docx", "not linted");
    let o = recite(&[&d.path().display().to_string()]);
    let out = stdout(&o);
    assert_eq!(out.matches("pincite-before-first-page").count(), 2, "{out}");
    assert!(out.contains("in 2 files"), "{out}");
}

#[test]
fn lints_a_docx_file() {
    let d = TempDir::new("docx");
    let bytes = DocxBuilder::new()
        .para_with_footnote(
            "The point is made below.",
            "2",
            vec![recite_testkit::run(
                "Doe v. Roe, 400 F.3d 100, 105 (S.D.N.Y. 2005).",
            )],
        )
        .build();
    let p = d.write_bytes("brief.docx", &bytes);
    let o = recite(&[&p.display().to_string()]);
    assert_eq!(code(&o), 1);
    let out = stdout(&o);
    assert!(out.contains("reporter-court-mismatch"), "{out}");
    assert!(out.contains("footnote 1"), "{out}");
}

#[test]
fn a_corrupt_docx_is_a_tool_error_not_a_crash() {
    let d = TempDir::new("corrupt");
    let p = d.write_bytes("broken.docx", b"PK\x03\x04 not really a zip");
    let o = recite(&[&p.display().to_string()]);
    assert_eq!(code(&o), 2);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("archive") || err.contains("document.xml"),
        "{err}"
    );
}

#[test]
fn stats_flag_reports_timings() {
    let (_d, p) = brief("Roe v. Wade, 410 U.S. 113, 164 (1973).\n");
    let out = stdout(&recite(&["--stats", &p]));
    assert!(out.contains("citations, read"), "{out}");
}

#[test]
fn color_is_off_when_not_a_terminal() {
    let (_d, p) = brief("Roe v. Wade, 410 U.S. 113, 98 (1973).\n");
    let out = stdout(&recite(&[&p]));
    assert!(!out.contains('\u{1b}'), "escape codes leaked into a pipe");

    let forced = stdout(&recite(&["--color", "always", &p]));
    assert!(forced.contains('\u{1b}'));
}

#[test]
fn version_and_help_work() {
    assert_eq!(code(&recite(&["--version"])), 0);
    let help = stdout(&recite(&["--help"]));
    assert!(help.contains("ALWD"));
    assert!(help.contains("--list-rules"));
    assert!(Path::new(BIN).exists());
}

#[test]
fn schema_switch_keeps_config_severities() {
    let d = TempDir::new("schemasev");
    d.write(
        "recite.toml",
        "[severity]\n\"usc-date-parenthetical\" = \"error\"\n",
    );
    let p = d.write("brief.txt", "See 42 U.S.C. \u{a7} 1983 (2018).\n");
    // The ALWD profile turns this rule off, but the config file promoted it.
    let out = stdout(&recite(&[&p.display().to_string()]));
    assert!(out.contains("error[usc-date-parenthetical]"), "{out}");
    // and it survives an explicit schema switch.
    let out = stdout(&recite(&["--schema", "bluebook", &p.display().to_string()]));
    assert!(out.contains("error[usc-date-parenthetical]"), "{out}");
    assert!(out.contains("Bluebook"), "{out}");
}

#[test]
fn a_symlink_loop_does_not_hang_the_walk() {
    let d = TempDir::new("symlink");
    d.write("a/brief.txt", "Roe v. Wade, 410 U.S. 113, 164 (1973).\n");
    #[cfg(unix)]
    {
        let _ = unix::fs::symlink(d.path(), d.path().join("a/loop"));
    }
    let o = recite(&["--no-config", &d.path().display().to_string()]);
    // Terminating is not enough: the linked directory must not be walked at all, so the
    // one real file is linted exactly once.
    let out = stdout(&o);
    assert!(out.contains("in 1 file "), "the loop was followed:\n{out}");
}

// ---------------------------------------------------------------------------
// Configuration discovery, output formats, validation.
// ---------------------------------------------------------------------------

/// Run recite with a working directory, for relative-path tests.
fn recite_in(dir: &Path, args: &[&str]) -> Output {
    command(args).current_dir(dir).output().expect("run recite")
}

#[test]
fn config_is_discovered_above_the_working_directory_for_a_relative_path() {
    let d = TempDir::new("reldiscover");
    d.write(
        "recite.toml",
        "[severity]\n\"reporter-series-year\" = \"off\"\n",
    );
    d.write(
        "sub/dir/brief.txt",
        "Doe v. Roe, 400 F.2d 100 (7th Cir. 2005).\n",
    );
    // cwd is two levels below the config; the argument is a bare file name.
    let out = stdout(&recite_in(&d.path().join("sub/dir"), &["brief.txt"]));
    assert!(
        !out.contains("reporter-series-year"),
        "config above cwd was not found:\n{out}"
    );
}

#[test]
fn each_file_uses_the_nearest_config_above_it() {
    let d = TempDir::new("perfile");
    d.write(
        "recite.toml",
        "[severity]\n\"reporter-series-year\" = \"off\"\n",
    );
    d.write(
        "sub/recite.toml",
        "[severity]\n\"reporter-series-year\" = \"error\"\n",
    );
    let other = d.write(
        "other/brief.txt",
        "Doe v. Roe, 400 F.2d 100 (7th Cir. 2005).\n",
    );
    let sub = d.write(
        "sub/brief.txt",
        "Doe v. Roe, 400 F.2d 100 (7th Cir. 2005).\n",
    );
    for order in [[&other, &sub], [&sub, &other]] {
        let o = recite(&[
            &order[0].display().to_string(),
            &order[1].display().to_string(),
        ]);
        let out = stdout(&o);
        assert_eq!(
            out.matches("error[reporter-series-year]").count(),
            1,
            "exactly the file under sub/ takes sub/'s config, whatever the argument order:\n{out}"
        );
        assert!(out.contains("sub/brief.txt"), "{out}");
        assert_eq!(code(&o), 1);
    }
}

#[test]
fn github_annotations_escape_property_values() {
    let d = TempDir::new("ghescape");
    let p = d.write(
        "Smith, John - brief.txt",
        "Roe v. Wade, 410 U.S. 113, 98 (1973).\n",
    );
    let out = stdout(&recite(&["--format", "github", &p.display().to_string()]));
    assert!(out.starts_with("::error file="), "{out}");
    assert!(
        out.contains("Smith%2C John - brief.txt"),
        "comma must be escaped:\n{out}"
    );
    assert!(
        out.contains("title=pincite-before-first-page (ALWD 12.2(b))"),
        "{out}"
    );
    // No raw comma may appear inside the file= property.
    let file_prop = out
        .split("file=")
        .nth(1)
        .unwrap()
        .split(",line=")
        .next()
        .unwrap();
    assert!(!file_prop.contains(','), "{file_prop}");
}

#[test]
fn a_docx_read_failure_names_the_file() {
    let d = TempDir::new("docxerr");
    let a = d.write_bytes("first.docx", b"not a zip at all");
    let b = d.write_bytes("second.docx", b"");
    let o = recite(&[
        "--no-config",
        &a.display().to_string(),
        &b.display().to_string(),
    ]);
    assert_eq!(code(&o), 2);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("first.docx"), "{err}");
    assert!(err.contains("second.docx"), "{err}");
    assert!(
        stdout(&o).contains("2 files could not be read"),
        "{}",
        stdout(&o)
    );
}

#[test]
fn json_and_github_output_report_unreadable_files() {
    let d = TempDir::new("jsonfail");
    let good = d.write("ok.txt", "Roe v. Wade, 410 U.S. 113, 98 (1973).\n");
    let bad = d.write_bytes("broken.docx", b"plain text with a docx extension");
    let o = recite(&[
        "--no-config",
        "--format",
        "json",
        &good.display().to_string(),
        &bad.display().to_string(),
    ]);
    assert_eq!(code(&o), 2);
    let v = json(&o);
    assert_eq!(v["summary"]["unreadable_files"], 1);
    let failures = v["failures"].as_array().unwrap();
    assert_eq!(failures.len(), 1);
    assert!(failures[0]["path"]
        .as_str()
        .unwrap()
        .ends_with("broken.docx"));
    assert!(!failures[0]["error"].as_str().unwrap().is_empty());

    let gh = stdout(&recite(&[
        "--no-config",
        "--format",
        "github",
        &good.display().to_string(),
        &bad.display().to_string(),
    ]));
    assert!(
        gh.lines()
            .any(|l| l.starts_with("::error file=") && l.contains("broken.docx")),
        "{gh}"
    );
}

#[test]
fn only_switches_on_a_rule_the_schema_turned_off() {
    let d = TempDir::new("onlyoff");
    let p = d.write("range.txt", "See 42 U.S.C. \u{a7} 1983 (2018).\n");
    let out = stdout(&recite(&[
        "--no-config",
        "--only",
        "usc-date-parenthetical",
        &p.display().to_string(),
    ]));
    assert!(
        out.contains("usc-date-parenthetical"),
        "--only must enable a rule the schema turned off:\n{out}"
    );
}

#[test]
fn only_switches_on_a_rule_the_config_turned_off() {
    let d = TempDir::new("onlycfg");
    d.write(
        "recite.toml",
        "[severity]\n\"reporter-series-year\" = \"off\"\n",
    );
    let p = d.write("brief.txt", "Doe v. Roe, 400 F.2d 100 (7th Cir. 2005).\n");
    let out = stdout(&recite(&[
        "--only",
        "reporter-series-year",
        &p.display().to_string(),
    ]));
    assert!(out.contains("reporter-series-year"), "{out}");
}

#[test]
fn absurd_option_values_are_rejected_by_the_config() {
    let d = TempDir::new("optrange");
    let cfg = d.write("bad.toml", "[options]\nseries_year_tolerance = -5\n");
    let p = d.write("brief.txt", "Doe v. Roe, 10 F.3d 100 (7th Cir. 1995).\n");
    let o = recite(&["-c", &cfg.display().to_string(), &p.display().to_string()]);
    assert_eq!(code(&o), 2);
    assert!(String::from_utf8_lossy(&o.stderr).contains("series_year_tolerance"));
}

#[test]
fn a_court_with_an_unknown_class_is_rejected_by_the_config() {
    let d = TempDir::new("badclass");
    let cfg = d.write(
        "bad.toml",
        "[[courts]]\nabbrev = \"Wash. Ct. App. Div. 1\"\nname = \"x\"\nclass = \"state-intermediate\"\n",
    );
    let p = d.write(
        "brief.txt",
        "Doe v. Roe, 100 P.3d 1, 5 (Wash. Ct. App. Div. 1 2005).\n",
    );
    let o = recite(&["-c", &cfg.display().to_string(), &p.display().to_string()]);
    assert_eq!(code(&o), 2);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("state-intermediate") && err.contains("state-inter"),
        "{err}"
    );
}

// ---------------------------------------------------------------------------
// Whole runs: mixed configurations, summaries, exit codes.
// ---------------------------------------------------------------------------

#[test]
fn a_symlinked_file_in_a_directory_is_linted() {
    let d = TempDir::new("filelink");
    let real = d.write("real.txt", "Roe v. Wade, 410 U.S. 113, 98 (1973).\n");
    fs::create_dir_all(d.path().join("dir")).unwrap();
    #[cfg(unix)]
    unix::fs::symlink(&real, d.path().join("dir/link.txt")).unwrap();
    let out = stdout(&recite(&[
        "--no-config",
        &d.path().join("dir").display().to_string(),
    ]));
    #[cfg(unix)]
    assert!(out.contains("in 1 file "), "{out}");
}

#[test]
fn exit_code_honours_each_files_own_config() {
    let d = TempDir::new("strictdir");
    d.write(
        "a_lax/brief.txt",
        "Roe v. Wade, 410 U.S. 113, 164 (1973).\n",
    );
    d.write(
        "b_strict/recite.toml",
        "[general]\nwarnings_as_errors = true\n",
    );
    d.write(
        "b_strict/brief.txt",
        "Doe v. Roe, 400 F.2d 100 (7th Cir. 2005).\n",
    );
    let o = recite(&[
        &d.path().join("a_lax/brief.txt").display().to_string(),
        &d.path().join("b_strict/brief.txt").display().to_string(),
    ]);
    assert_eq!(
        code(&o),
        1,
        "the only warning is in a strict directory:\n{}",
        stdout(&o)
    );
}

#[test]
fn json_carries_per_file_timings() {
    let d = TempDir::new("jsontimings");
    let p = d.write("brief.txt", "Roe v. Wade, 410 U.S. 113, 164 (1973).\n");
    let v = json(&recite(&[
        "--no-config",
        "--format",
        "json",
        &p.display().to_string(),
    ]));
    let stats = &v["files"][0]["stats"];
    for k in ["read_ms", "parse_ms", "rules_ms"] {
        assert!(stats[k].as_f64().is_some(), "missing {k} in {stats}");
    }
}

/// `recite … | head`: the reader takes what it wants and closes the pipe. Far more is
/// written than a pipe holds, so the run is still writing, or blocked writing, when the
/// reader goes, whichever of the two gets there first.
#[cfg(unix)]
#[test]
fn a_reader_that_closes_the_pipe_ends_the_run_quietly() {
    let input = "Doe vs. Roe, 400 F.2d 100, 90 (S.D.N.Y. 2005).\n\n".repeat(4000);
    let mut child = command(&["--stdin", "--no-config"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn recite");
    drop(child.stdout.take());
    let mut stdin = child.stdin.take().expect("stdin was piped");
    stdin.write_all(input.as_bytes()).expect("write stdin");
    drop(stdin);
    let o = child.wait_with_output().expect("wait for recite");
    assert_eq!(stderr(&o), "", "a closed pipe is not an error to report");
    assert_eq!(code(&o), 141, "the status of a process a closed pipe ended");
}

#[test]
fn an_unreadable_subdirectory_does_not_abort_the_run() {
    let d = TempDir::new("lockeddir");
    d.write(
        "ok/brief.txt",
        "Doe v. Roe, 400 F.2d 100 (7th Cir. 2005).\n",
    );
    let locked = d.path().join("locked");
    fs::create_dir_all(&locked).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&locked, Permissions::from_mode(0o000)).unwrap();
    }
    let o = recite(&["--no-config", &d.path().display().to_string()]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&locked, Permissions::from_mode(0o755)).unwrap();
        let out = stdout(&o);
        assert!(
            out.contains("reporter-series-year"),
            "the readable file must still be linted:\n{out}"
        );
        assert!(out.contains("could not be read"), "{out}");
        assert_eq!(code(&o), 2);
    }
}

#[test]
fn failure_messages_name_the_path_once() {
    let d = TempDir::new("oncepath");
    let bad = d.write_bytes("fake.docx", b"plain text");
    let o = recite(&[
        "--no-config",
        "--format",
        "json",
        &bad.display().to_string(),
    ]);
    let v = json(&o);
    let err = v["failures"][0]["error"].as_str().unwrap();
    assert!(
        !err.contains("fake.docx"),
        "path repeated inside the message: {err}"
    );
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert_eq!(stderr.matches("fake.docx").count(), 1, "{stderr}");
}

#[test]
fn color_values_are_validated() {
    let o = recite(&["--color", "bogus", "--stdin"]);
    assert_eq!(code(&o), 2);
    assert!(String::from_utf8_lossy(&o.stderr).contains("bogus"));
    let d = TempDir::new("colorcase");
    let p = d.write("brief.txt", "Roe v. Wade, 410 U.S. 113, 98 (1973).\n");
    assert!(stdout(&recite(&[
        "--no-config",
        "--color",
        "ALWAYS",
        &p.display().to_string()
    ]))
    .contains('\u{1b}'));
}

#[test]
fn docm_is_walked_like_docx() {
    let d = TempDir::new("docm");
    d.write_bytes("x.docm", b"plain text with a Word extension");
    let o = recite(&["--no-config", &d.path().display().to_string()]);
    assert_eq!(
        code(&o),
        2,
        "the .docm must be attempted and fail loudly:\n{}",
        stdout(&o)
    );
}

#[test]
fn the_same_file_under_two_spellings_is_one_file() {
    let d = TempDir::new("dupspell");
    d.write("brief.txt", "Doe v. Roe, 400 F.2d 100 (7th Cir. 2005).\n");
    let out = stdout(&recite_in(
        d.path(),
        &["--no-config", "brief.txt", "./brief.txt"],
    ));
    assert!(out.contains("in 1 file "), "{out}");
}

// ---------------------------------------------------------------------------
// Document type. ALWD 9.2(e) and 19.2(a)(2) give court filings and academic
// footnotes their own typographic conventions.
// ---------------------------------------------------------------------------

#[test]
fn a_court_filing_may_close_up_reporter_spacing() {
    let d = TempDir::new("courtdoc");
    let p = d.write(
        "brief.txt",
        "Smith v. Jones, 100 F.Supp.2d 1, 5 (D. Mass. 2000).\n",
    );
    // The default practice profile requires the spaces.
    let out = stdout(&recite(&["--no-config", &p.display().to_string()]));
    assert!(out.contains("reporter-spacing"), "{out}");

    // Rule 9.2(e) permits closing them in a document filed with a court.
    let cfg = d.write("court.toml", "[general]\ndocument_type = \"court\"\n");
    let out = stdout(&recite(&[
        "-c",
        &cfg.display().to_string(),
        &p.display().to_string(),
    ]));
    assert!(!out.contains("reporter-spacing"), "{out}");

    // The ordinal is still checked in court mode.
    let p2 = d.write(
        "brief2.txt",
        "Smith v. Jones, 100 F.Supp.2nd 1, 5 (D. Mass. 2000).\n",
    );
    let out = stdout(&recite(&[
        "-c",
        &cfg.display().to_string(),
        &p2.display().to_string(),
    ]));
    assert!(out.contains("reporter-ordinal-form"), "{out}");

    // The closed-up form keeps the guide's typographic apostrophe.
    let p3 = d.write(
        "brief3.txt",
        "Smith v. Jones, 100 F.App\u{2019}x 1 (2d Cir. 2004).\n",
    );
    let out = stdout(&recite(&[
        "-c",
        &cfg.display().to_string(),
        &p3.display().to_string(),
    ]));
    assert!(!out.contains("reporter-spacing"), "{out}");

    // Closing up removes spaces; it does not add them.
    let p4 = d.write(
        "brief4.txt",
        "Smith v. Jones, 100 F. 3d 1 (2d Cir. 1996).\n",
    );
    let out = stdout(&recite(&[
        "-c",
        &cfg.display().to_string(),
        &p4.display().to_string(),
    ]));
    assert!(out.contains("reporter-spacing"), "{out}");
}

#[test]
fn an_academic_footnote_sets_a_full_cite_case_name_in_roman() {
    let d = TempDir::new("academic");
    // Markdown carries the emphasis the typeface rules need.
    let p = d.write("note.md", "Roe v. Wade, 410 U.S. 113, 164 (1973).\n");
    let out = stdout(&recite(&["--no-config", &p.display().to_string()]));
    assert!(
        out.contains("case-name-not-italic"),
        "practice default:\n{out}"
    );

    let cfg = d.write("academic.toml", "[general]\ndocument_type = \"academic\"\n");
    let out = stdout(&recite(&[
        "-c",
        &cfg.display().to_string(),
        &p.display().to_string(),
    ]));
    assert!(
        !out.contains("case-name-not-italic"),
        "ALWD 19.2(a)(2): a full citation's case name is roman in an academic footnote:\n{out}"
    );
}

// ---------------------------------------------------------------------------
// Schema selection. Each of these was a defect: the flag was unusable with a
// tuned config, and two commands answered for a manual that does not state the
// rule they were given.
// ---------------------------------------------------------------------------

/// `[severity]` is validated against the schema in force, so `--schema` has to be known
/// before the config file is read. It was applied afterwards, and a config that named a
/// rule of the requested manual was rejected for naming a rule of a manual not in use.
#[test]
fn the_schema_flag_works_with_a_config_that_tunes_that_schemas_rules() {
    let d = TempDir::new("schema-flag");
    let cfg = fixture(
        &d,
        "recite.toml",
        "[severity]\nyear-bracket-form = \"error\"\n",
    );
    let doc = fixture(
        &d,
        "factum.txt",
        "Bhasin v Hrynew, (2014) 3 SCR 494 at para 33.\n",
    );
    let o = recite(&["--schema", "mcgill", "--config", &cfg, &doc]);
    assert_eq!(
        o.status.code(),
        Some(1),
        "expected findings, got:\n{}\n{}",
        stdout(&o),
        stderr(&o)
    );
    assert!(
        stdout(&o).contains("year-bracket-form"),
        "the rule the config asked for did not run:\n{}",
        stdout(&o)
    );
}

/// The file's own schema is still parsed even when overridden, so a typo in a committed
/// config is reported rather than masked by whoever passes the flag.
#[test]
fn a_typo_in_the_config_schema_is_reported_even_when_overridden() {
    let d = TempDir::new("schema-typo");
    let cfg = fixture(&d, "recite.toml", "[general]\nschema = \"oscola\"\n");
    let doc = fixture(&d, "brief.txt", "Roe v. Wade, 410 U.S. 113 (1973).\n");
    let o = recite(&["--schema", "mcgill", "--config", &cfg, &doc]);
    assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
    assert!(stderr(&o).contains("oscola"), "{}", stderr(&o));
}

/// `--only` a rule this manual does not state used to report `clean` and exit 0, which
/// reads as a passing check. It errors, as the `[severity]` route already did.
#[test]
fn only_a_rule_the_manual_does_not_state_is_an_error() {
    let d = TempDir::new("only-foreign");
    let doc = fixture(&d, "brief.txt", "Roe v. Wade, 410 U.S. 113 (1973).\n");
    let o = recite(&["--schema", "alwd", "--only", "year-bracket-form", &doc]);
    assert_eq!(o.status.code(), Some(2), "{}{}", stdout(&o), stderr(&o));
    assert!(
        stderr(&o).contains("not a rule of the ALWD"),
        "{}",
        stderr(&o)
    );
    // The same request under the manual that does state it is fine.
    let ca = fixture(&d, "factum.txt", "Bhasin v Hrynew, (2014) 3 SCR 494.\n");
    let o = recite(&["--schema", "mcgill", "--only", "year-bracket-form", &ca]);
    assert_eq!(o.status.code(), Some(1), "{}{}", stdout(&o), stderr(&o));
}

/// `--explain` printed a rule under the name of a manual that is silent on it, while
/// `--list-rules` correctly omitted it. The two now agree.
#[test]
fn explain_declines_a_rule_the_manual_does_not_state() {
    let o = recite(&["--schema", "alwd", "--explain", "year-bracket-form"]);
    assert_eq!(o.status.code(), Some(2), "{}", stdout(&o));
    let said = stderr(&o);
    assert!(said.contains("not a rule of the ALWD"), "{said}");
    assert!(
        said.contains("McGill"),
        "it should say which manual does: {said}"
    );
    // And it still explains a rule the manual does state.
    let o = recite(&["--schema", "mcgill", "--explain", "year-bracket-form"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(stdout(&o).contains("McGill"), "{}", stdout(&o));
}

/// An unknown `--schema` names the valid ones, as the config route always did.
#[test]
fn an_unknown_schema_flag_lists_the_valid_names() {
    let d = TempDir::new("schema-unknown");
    let doc = fixture(&d, "brief.txt", "Roe v. Wade, 410 U.S. 113 (1973).\n");
    let o = recite(&["--schema", "oscola", &doc]);
    assert_eq!(o.status.code(), Some(2));
    let said = stderr(&o);
    for name in ["alwd", "bluebook", "indigo", "mcgill"] {
        assert!(said.contains(name), "{name} missing from: {said}");
    }
}

// ---------------------------------------------------------------------------
// CourtListener lookup, against a stand-in server
//
// Nothing here touches the network: a loopback server answers as the API does, and the
// endpoint reaches recite through COURT_LISTENER_URL, the only channel trusted to carry
// it alongside the key.
// ---------------------------------------------------------------------------

mod lookup {
    use super::*;
    use std::collections::BTreeMap;
    use std::io::{BufRead, BufReader, Read as _};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    /// One request the stand-in received.
    #[derive(Debug, Clone)]
    pub struct Seen {
        /// The decoded form fields.
        pub form: BTreeMap<String, String>,
        pub auth: String,
        /// The citations the `text` field carried, one per line.
        pub citations: Vec<String>,
    }

    /// An answer: an HTTP status, optional `Retry-After`, and a body.
    pub struct Reply {
        pub status: u16,
        pub retry_after: Option<String>,
        pub body: String,
    }

    impl Reply {
        pub fn ok(body: String) -> Reply {
            Reply {
                status: 200,
                retry_after: None,
                body,
            }
        }
        pub fn status(status: u16, body: &str) -> Reply {
            Reply {
                status,
                retry_after: None,
                body: body.to_string(),
            }
        }
        pub fn retry(body: &str, retry_after: Option<&str>) -> Reply {
            Reply {
                status: 429,
                retry_after: retry_after.map(|s| s.to_string()),
                body: body.to_string(),
            }
        }
    }

    /// A minimal HTTP/1.1 server on a loopback port. `answer` maps a request, and the
    /// number of requests already served, to a reply.
    pub fn serve(
        answer: impl Fn(&Seen, usize) -> Reply + Send + 'static,
    ) -> (String, Arc<AtomicUsize>, Arc<Mutex<Vec<Seen>>>) {
        use std::fmt::Write as _;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let url = format!(
            "http://{}/",
            listener
                .local_addr()
                .expect("a bound listener has an address")
        );
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (c2, s2) = (count.clone(), seen.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { break };
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                let mut length = 0usize;
                let mut auth = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                loop {
                    line.clear();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    let lower = line.to_ascii_lowercase();
                    if let Some(v) = lower.strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap_or(0);
                    }
                    if lower.starts_with("authorization:") {
                        auth = line["authorization:".len()..].trim().to_string();
                    }
                }
                let mut body = vec![0u8; length];
                reader.read_exact(&mut body).ok();
                let body = String::from_utf8_lossy(&body);
                let form: BTreeMap<String, String> = body
                    .split('&')
                    .filter(|kv| !kv.is_empty())
                    .map(|kv| {
                        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
                        (decode(k), decode(v))
                    })
                    .collect();
                let citations = form
                    .get("text")
                    .map(|t| {
                        t.lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .map(|l| l.to_string())
                            .collect()
                    })
                    .unwrap_or_default();
                let req = Seen {
                    form,
                    auth,
                    citations,
                };
                let n = c2.fetch_add(1, Ordering::SeqCst);
                s2.lock()
                    .expect("no thread panicked holding it")
                    .push(req.clone());
                let reply = answer(&req, n);
                let mut head = format!(
                    "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                    reply.status,
                    reply.body.len()
                );
                if let Some(ra) = &reply.retry_after {
                    let _ = write!(head, "Retry-After: {ra}\r\n");
                }
                head.push_str("\r\n");
                let mut stream = reader.into_inner();
                stream.write_all(head.as_bytes()).ok();
                stream.write_all(reply.body.as_bytes()).ok();
                stream.flush().ok();
            }
        });
        (url, count, seen)
    }

    fn decode(s: &str) -> String {
        let bytes = s.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'+' => out.push(b' '),
                b'%' if i + 2 < bytes.len() => {
                    let hex = &s[i + 1..i + 3];
                    out.push(u8::from_str_radix(hex, 16).unwrap_or(b'?'));
                    i += 2;
                }
                b => out.push(b),
            }
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// The item a given citation gets, keyed on the citation as sent.
    fn item_for(citation: &str, start: usize) -> String {
        let clusters = |c: &str| format!(r#""clusters":[{c}]"#);
        let (status, rest) = match citation {
            "410 U.S. 113" => (
                200,
                clusters(
                    r#"{"id":108713,"case_name":"Roe v. Wade","date_filed":"1973-01-22","absolute_url":"/opinion/108713/roe-v-wade/"}"#,
                ),
            ),
            "410 U.S. 999" => (404, clusters("")),
            "400 F.3d 100" => (
                200,
                clusters(
                    r#"{"case_name":"Doe v. Roe","date_filed":"2004-12-30","absolute_url":"/opinion/1/doe-v-roe/"}"#,
                ),
            ),
            "100 F.3d 1" => (
                300,
                clusters(
                    r#"{"case_name":"A v. B","date_filed":"1996-01-01","absolute_url":"/opinion/2/a/"},{"case_name":"C v. D","date_filed":"1996-01-02","absolute_url":"/opinion/3/c/"}"#,
                ),
            ),
            "86 S. Ct. 1602" => (
                200,
                clusters(
                    r#"{"case_name":"Miranda v. Arizona","date_filed":"1966-06-13","absolute_url":"/opinion/4/m/"}"#,
                ),
            ),
            "347 U.S. 483" => (
                200,
                clusters(
                    r#"{"case_name":"Brown v. Board of Education","date_filed":"1954-05-17","absolute_url":"/opinion/5/brown/"}"#,
                ),
            ),
            _ => (
                400,
                r#""error_message":"Unknown reporter","clusters":[]"#.to_string(),
            ),
        };
        format!(
            r#"{{"citation":"{citation}","normalized_citations":["{citation}"],"start_index":{start},"end_index":{},"status":{status},{rest}}}"#,
            start + citation.chars().count()
        )
    }

    /// Answer a whole batch the way the API does, with each item's `start_index`
    /// pointing at the citation's position in the text that was sent.
    pub fn answer_batch(req: &Seen) -> Reply {
        let text = req.form.get("text").cloned().unwrap_or_default();
        let mut items = Vec::new();
        let mut offset = 0usize;
        for line in text.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                items.push(item_for(trimmed, offset));
            }
            offset += line.chars().count() + 1;
        }
        Reply::ok(format!("[{}]", items.join(",")))
    }

    pub const BRIEF: &str =
        "Roe v. Wade, 410 U.S. 113, 164 (1973). Id. at 165. Roe, 410 U.S. at 166.\n\n\
        See Roe v. Wade, 410 U.S. 113 (1973); Doe v. Roe, 410 U.S. 999 (1973).\n\n\
        Doe v. Roe, 400 F.3d 100 (7th Cir. 2005); Smith v. Jones, 100 F.3d 1 (1st Cir. 1996).\n\n\
        Miranda v. Arizona, 86 S.Ct. 1602 (1966).\n";

    pub fn config(dir: &TempDir, extra: &str) -> String {
        fixture(
            dir,
            "recite.toml",
            &format!("[options]\ncurrent_year = 2026\n\n[lookup]\n{extra}"),
        )
    }

    /// Run recite with a key and, unless `url` is `None`, an endpoint — both through the
    /// environment, which is the only channel allowed to name one.
    pub fn recite_with_key(args: &[&str], key: Option<&str>, url: Option<&str>) -> Output {
        let mut cmd = command(args);
        if let Some(k) = key {
            cmd.env("COURT_LISTENER_API_KEY", k);
        }
        if let Some(u) = url {
            cmd.env("COURT_LISTENER_URL", u);
        }
        cmd.output().expect("run recite")
    }
}

#[test]
fn lookup_reports_what_courtlistener_says_about_each_distinct_citation() {
    let (url, count, seen) = lookup::serve(|req, _| lookup::answer_batch(req));
    let d = TempDir::new("cl");
    let cfg = lookup::config(&d, "");
    let p = fixture(&d, "brief.txt", BRIEF);
    let o = lookup::recite_with_key(&["--config", &cfg, &p], Some("test-key"), Some(&url));
    let out = stdout(&o);
    let err = stderr(&o);
    assert_eq!(code(&o), 0, "{out}\n{err}");

    // Five distinct full citations, and they go in ONE request: the endpoint throttles
    // requests as well as citations, so one request per citation would be throttled off
    // a default account after a handful.
    assert_eq!(count.load(atomic::Ordering::SeqCst), 1, "{out}");
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].auth, "Token test-key");
    let mut sent = seen[0].citations.clone();
    sent.sort();
    // `S.Ct.` goes out in the table's spelling; the short forms and `Id.` do not go at
    // all; Roe is cited twice and sent once.
    assert_eq!(
        sent,
        [
            "100 F.3d 1",
            "400 F.3d 100",
            "410 U.S. 113",
            "410 U.S. 999",
            "86 S. Ct. 1602"
        ]
    );

    assert!(out.contains("warning[lookup-not-found]"), "{out}");
    assert!(
        out.contains("CourtListener has no opinion at 410 U.S. 999"),
        "{out}"
    );
    assert!(out.contains("CourtListener \u{2014} verification"), "{out}");
    assert!(out.contains("warning[lookup-year-mismatch]"), "{out}");
    assert!(
        out.contains("400 F.3d 100 was decided in 2004 according to CourtListener, not 2005"),
        "{out}"
    );
    assert!(out.contains("suggestion: \"2004\""), "{out}");
    assert!(out.contains("warning[lookup-ambiguous]"), "{out}");
    assert!(
        out.contains("100 F.3d 1 matches 2 opinions on CourtListener"),
        "{out}"
    );
    assert!(
        out.contains(
            "note: A v. B, decided 1996-01-01: https://www.courtlistener.com/opinion/2/a/"
        ),
        "{out}"
    );
    // The found ones stay silent, and the summary reports the lookup on its own line.
    assert!(!out.contains("lookup-reporter-unknown"), "{out}");
    assert!(out.contains("CourtListener: verified 5 citations"), "{out}");
    assert!(out.contains("3 found, 1 not found, 1 ambiguous"), "{out}");
    assert!(
        out.contains("brief.txt:3:39 warning[lookup-not-found]"),
        "{out}"
    );
    // The year finding quotes the document, not a number recite rendered itself.
    assert!(out.contains("| 2005"), "{out}");
}

/// A decision cited to Westlaw or Lexis has no reporter page. CourtListener's own table
/// carries `WL` and `U.S. Dist. LEXIS`, so it would answer "not found" rather than
/// "unknown reporter", and every correctly cited unpublished decision in a brief would
/// be reported as missing.
#[test]
fn database_and_neutral_citations_are_never_sent() {
    let (url, count, seen) = lookup::serve(|req, _| lookup::answer_batch(req));
    let d = TempDir::new("cl-db");
    let cfg = lookup::config(&d, "");
    let p = fixture(
        &d,
        "brief.txt",
        "Smith v. Jones, No. 04-cv-123, 2005 WL 123456, at *3 (S.D.N.Y. Mar. 1, 2005).\n\n\
         Doe v. Roe, 2010 U.S. Dist. LEXIS 4321 (D. Mass. 2010).\n\n\
         Pub. v. Dom., 2019 OK 39.\n\n\
         Roe v. Wade, 410 U.S. 113 (1973).\n",
    );
    let o = lookup::recite_with_key(&["--config", &cfg, &p], Some("k"), Some(&url));
    let out = stdout(&o);
    assert_eq!(code(&o), 0, "{out}\n{}", stderr(&o));
    assert_eq!(count.load(atomic::Ordering::SeqCst), 1);
    assert_eq!(
        seen.lock().unwrap()[0].citations,
        ["410 U.S. 113"],
        "only the reported decision may be sent"
    );
    assert!(!out.contains("lookup-"), "{out}");
}

#[test]
fn lookup_findings_are_in_json_and_github_output_and_count_for_the_exit_code() {
    let (url, _, _) = lookup::serve(|req, _| lookup::answer_batch(req));
    let d = TempDir::new("cl-json");
    let cfg = lookup::config(&d, "");
    let p = fixture(&d, "brief.txt", BRIEF);

    let o = lookup::recite_with_key(
        &["--config", &cfg, "--format", "json", &p],
        Some("k"),
        Some(&url),
    );
    let v = json(&o);
    let l = &v["summary"]["lookup"];
    assert_eq!(l["provider"], "courtlistener");
    assert_eq!(l["queried"], 5);
    assert_eq!(l["answered"], 5);
    assert_eq!(l["found"], 3);
    assert_eq!(l["not_found"], 1);
    assert_eq!(l["ambiguous"], 1);
    assert_eq!(l["unverifiable"], 0);
    assert!(l.get("error").is_none(), "{l}");
    assert!(l["elapsed_ms"].is_number(), "{l}");
    let nf = v["files"][0]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["rule"] == "lookup-not-found")
        .expect("the not-found finding");
    assert_eq!(nf["schema_rule"], "CourtListener");

    let o = lookup::recite_with_key(
        &["--config", &cfg, "--format", "github", &p],
        Some("k"),
        Some(&url),
    );
    assert!(
        stdout(&o).contains("::warning file=")
            && stdout(&o).contains("lookup-not-found (CourtListener)"),
        "{}",
        stdout(&o)
    );

    // A lookup warning fails a -W run even when the document is otherwise clean of
    // warnings, so the assertion cannot pass on the fixture's own offline findings.
    let clean = fixture(&d, "clean.txt", "Doe v. Roe, 410 U.S. 999 (1973).\n");
    let o = lookup::recite_with_key(&["--config", &cfg, &clean], Some("k"), Some(&url));
    assert_eq!(code(&o), 0, "{}", stdout(&o));
    let offline_warnings = recite(&["--config", &cfg, "-W", &clean]);
    assert_eq!(
        code(&offline_warnings),
        0,
        "the fixture must be clean without the lookup: {}",
        stdout(&offline_warnings)
    );
    let o = lookup::recite_with_key(&["--config", &cfg, "-W", &clean], Some("k"), Some(&url));
    assert_eq!(code(&o), 1, "{}", stdout(&o));
    assert!(stdout(&o).contains("lookup-not-found"), "{}", stdout(&o));

    // Severity is configurable like any other rule.
    let strict = lookup::config(
        &d,
        "\n[severity]\n\"lookup-not-found\" = \"error\"\n\"lookup-ambiguous\" = \"off\"\n\"lookup-year-mismatch\" = \"off\"\n\"lookup-case-name-mismatch\" = \"off\"\n",
    );
    let o = lookup::recite_with_key(&["--config", &strict, &p], Some("k"), Some(&url));
    assert_eq!(code(&o), 1, "{}", stdout(&o));
    assert!(
        stdout(&o).contains("error[lookup-not-found]"),
        "{}",
        stdout(&o)
    );
    assert!(!stdout(&o).contains("lookup-ambiguous"), "{}", stdout(&o));
    let o = lookup::recite_with_key(
        &["--config", &strict, "--only", "lookup-ambiguous", &p],
        Some("k"),
        Some(&url),
    );
    assert!(
        stdout(&o).contains("warning[lookup-ambiguous]"),
        "{}",
        stdout(&o)
    );
    assert!(!stdout(&o).contains("lookup-not-found"), "{}", stdout(&o));
}

/// The one case where CourtListener not carrying a reporter is worth saying: recite's
/// own table does carry it, so `reporter-unknown` stays silent and nothing else would
/// tell the reader the citation went unverified.
#[test]
fn a_reporter_recite_knows_and_courtlistener_does_not_is_reported() {
    let (url, _, seen) = lookup::serve(|req, _| lookup::answer_batch(req));
    let d = TempDir::new("cl-repunknown");
    let cfg = lookup::config(
        &d,
        "\n[[reporters]]\nabbrev = \"Tribal Ct. Rptr.\"\nname = \"Tribal Court Reporter\"\nfamily = \"tribal\"\nstart = 1990\ncourt_classes = [\"state-trial\"]\n",
    );
    let p = fixture(
        &d,
        "brief.txt",
        "Doe v. Roe, 12 Tribal Ct. Rptr. 34 (Wash. Super. Ct. 1999).\n",
    );
    let o = lookup::recite_with_key(&["--config", &cfg, &p], Some("k"), Some(&url));
    let out = stdout(&o);
    assert_eq!(
        seen.lock().unwrap()[0].citations,
        ["12 Tribal Ct. Rptr. 34"]
    );
    assert!(out.contains("warning[lookup-reporter-unknown]"), "{out}");
    assert!(
        out.contains("CourtListener does not carry Tribal Ct. Rptr."),
        "{out}"
    );
    // recite's own rule said nothing, because the table it was given holds the reporter.
    assert!(!out.contains("[reporter-unknown]"), "{out}");

    // Where recite's own rule does fire, the database says nothing on top of it.
    let bare = lookup::config(&d, "");
    let p2 = fixture(&d, "other.txt", "Doe v. Roe, 12 Zzz. Rptr. 34 (1999).\n");
    let o = lookup::recite_with_key(&["--config", &bare, &p2], Some("k"), Some(&url));
    assert!(stdout(&o).contains("[reporter-unknown]"), "{}", stdout(&o));
    assert!(
        !stdout(&o).contains("lookup-reporter-unknown"),
        "{}",
        stdout(&o)
    );
}

#[test]
fn no_lookup_without_a_key_or_with_offline_or_when_disabled() {
    let (url, count, _) = lookup::serve(|_, _| Reply::status(401, r#"{"detail":"never"}"#));
    let d = TempDir::new("cl-off");
    let cfg = lookup::config(&d, "");
    let p = fixture(&d, "brief.txt", BRIEF);
    let silent = |o: &Output| {
        let out = stdout(o);
        assert_eq!(code(o), 0, "{out}");
        assert!(!out.contains("[lookup-"), "{out}");
        assert!(!out.contains("CourtListener:"), "{out}");
    };
    silent(&lookup::recite_with_key(
        &["--config", &cfg, &p],
        None,
        Some(&url),
    ));
    silent(&lookup::recite_with_key(
        &["--config", &cfg, &p],
        Some("   "),
        Some(&url),
    ));
    silent(&lookup::recite_with_key(
        &["--config", &cfg, "--offline", &p],
        Some("k"),
        Some(&url),
    ));
    let disabled = lookup::config(&d, "enabled = false\n");
    silent(&lookup::recite_with_key(
        &["--config", &disabled, &p],
        Some("k"),
        Some(&url),
    ));
    // Every lookup rule switched off is also a reason not to send anything.
    let all_off = lookup::config(
        &d,
        "\n[severity]\n\"lookup-not-found\" = \"off\"\n\"lookup-ambiguous\" = \"off\"\n\"lookup-reporter-unknown\" = \"off\"\n\"lookup-year-mismatch\" = \"off\"\n\"lookup-case-name-mismatch\" = \"off\"\n",
    );
    silent(&lookup::recite_with_key(
        &["--config", &all_off, &p],
        Some("k"),
        Some(&url),
    ));
    let o = lookup::recite_with_key(
        &["--config", &cfg, "--format", "json", &p],
        None,
        Some(&url),
    );
    let v = json(&o);
    assert!(v["summary"]["lookup"].is_null(), "{}", v["summary"]);
    assert_eq!(count.load(atomic::Ordering::SeqCst), 0);

    // Asking for a lookup rule by name and getting silence is explained.
    let o = lookup::recite_with_key(
        &["--config", &cfg, "--only", "lookup-not-found", &p],
        None,
        Some(&url),
    );
    assert!(
        stderr(&o).contains("COURT_LISTENER_API_KEY is not set"),
        "{}",
        stderr(&o)
    );
}

/// A file whose own configuration switches the lookup off must not have its citations
/// sent because another file in the same run wanted one.
#[test]
fn a_projects_opt_out_is_honoured_in_a_multi_directory_run() {
    let (url, _, seen) = lookup::serve(|req, _| lookup::answer_batch(req));
    let d = TempDir::new("cl-optout");
    d.write("yes/recite.toml", "[options]\ncurrent_year = 2026\n");
    d.write(
        "no/recite.toml",
        "[options]\ncurrent_year = 2026\n\n[lookup]\nenabled = false\n",
    );
    d.write("yes/a.txt", "Roe v. Wade, 410 U.S. 113 (1973).\n");
    d.write("no/b.txt", "Doe v. Roe, 410 U.S. 999 (1973).\n");
    let o = lookup::recite_with_key(&[d.path().to_str().unwrap()], Some("k"), Some(&url));
    let out = stdout(&o);
    let sent = seen.lock().unwrap();
    assert_eq!(
        sent[0].citations,
        ["410 U.S. 113"],
        "the opted-out file's citation was sent anyway: {out}"
    );
    assert!(!out.contains("lookup-not-found"), "{out}");
    assert!(out.contains("1 file switched the lookup off"), "{out}");
}

#[test]
fn a_rejected_key_is_a_tool_error_that_keeps_the_offline_findings() {
    let (url, _, _) = lookup::serve(|_, _| Reply::status(401, r#"{"detail":"Invalid token."}"#));
    let d = TempDir::new("cl-401");
    let cfg = lookup::config(&d, "");
    let p = fixture(&d, "brief.txt", "Roe v. Wade, 410 U.S. 113, 98 (1973).\n");
    let o = lookup::recite_with_key(&["--config", &cfg, &p], Some("bad"), Some(&url));
    let out = stdout(&o);
    let err = stderr(&o);
    assert_eq!(code(&o), 2, "{out}\n{err}");
    assert!(err.contains("rejected the API key"), "{err}");
    assert!(err.contains("COURT_LISTENER_API_KEY"), "{err}");
    assert!(!err.contains("bad"), "the key must not be echoed: {err}");
    assert_eq!(
        err.matches("lookup failed").count(),
        1,
        "the prefix is added once: {err}"
    );
    assert!(out.contains("pincite-before-first-page"), "{out}");
    assert!(out.contains("could not verify any of 1 citations"), "{out}");

    let o = lookup::recite_with_key(
        &["--config", &cfg, "--format", "json", &p],
        Some("bad"),
        Some(&url),
    );
    assert_eq!(code(&o), 2);
    let v = json(&o);
    let e = v["summary"]["lookup"]["error"].as_str().unwrap();
    assert!(e.contains("rejected"), "{v}");
    assert!(
        !e.contains("lookup failed"),
        "the prefix is not doubled: {e}"
    );
    let o = lookup::recite_with_key(
        &["--config", &cfg, "--format", "github", &p],
        Some("bad"),
        Some(&url),
    );
    let line = stdout(&o)
        .lines()
        .find(|l| l.contains("CourtListener lookup failed"))
        .expect("an annotation")
        .to_string();
    assert_eq!(line.matches("lookup failed").count(), 1, "{line}");
}

/// The answers that did arrive are kept, so a run that checked most of its citations
/// reports what it found instead of nothing.
#[test]
fn verdicts_received_before_a_failure_are_kept() {
    use std::fmt::Write as _;

    // 450 citations is three batches; the third is refused.
    let (url, _, _) = lookup::serve(|_, n| {
        if n < 2 {
            Reply::ok(
                r#"[{"citation":"x","start_index":0,"status":404,"clusters":[]}]"#.to_string(),
            )
        } else {
            Reply::status(401, r#"{"detail":"Invalid token."}"#)
        }
    });
    let d = TempDir::new("cl-partial");
    let cfg = lookup::config(&d, "");
    let mut brief = String::new();
    for i in 1..=450u32 {
        let _ = write!(
            brief,
            "Doe v. Roe, {} F.3d {} (7th Cir. 2005).\n\n",
            100 + i,
            i
        );
    }
    let p = fixture(&d, "brief.txt", &brief);
    let o = lookup::recite_with_key(&["--config", &cfg, &p], Some("k"), Some(&url));
    let out = stdout(&o);
    assert_eq!(code(&o), 2, "{out}");
    assert!(
        out.contains("verified 400 of 450 citations, then stopped"),
        "{out}"
    );
    // And the verdicts that did arrive produced findings.
    assert!(out.contains("lookup-reporter-unknown"), "{out}");
}

#[test]
fn a_throttled_request_is_retried_as_the_server_directs() {
    // Retry-After, the header the site-wide request throttle sends.
    let (url, count, _) = lookup::serve(|req, n| {
        if n == 0 {
            Reply::retry(
                r#"{"detail":"Request was throttled. Expected available in 1 second."}"#,
                Some("1"),
            )
        } else {
            lookup::answer_batch(req)
        }
    });
    let d = TempDir::new("cl-429");
    let cfg = lookup::config(&d, "");
    let p = fixture(&d, "brief.txt", "Doe v. Roe, 410 U.S. 999 (1973).\n");
    let o = lookup::recite_with_key(&["--config", &cfg, &p], Some("k"), Some(&url));
    let out = stdout(&o);
    assert_eq!(code(&o), 0, "{out}\n{}", stderr(&o));
    assert!(out.contains("lookup-not-found"), "{out}");
    assert!(
        stderr(&o).contains("asked recite to wait"),
        "{}",
        stderr(&o)
    );
    assert_eq!(count.load(atomic::Ordering::SeqCst), 2);

    // The same, with the wait only in the prose of `detail`.
    let (url, count, _) = lookup::serve(|req, n| {
        if n == 0 {
            Reply::retry(
                r#"{"detail":"Request was throttled. Expected available in 1 seconds."}"#,
                None,
            )
        } else {
            lookup::answer_batch(req)
        }
    });
    let o = lookup::recite_with_key(&["--config", &cfg, &p], Some("k"), Some(&url));
    assert_eq!(code(&o), 0, "{}", stdout(&o));
    assert_eq!(count.load(atomic::Ordering::SeqCst), 2);
}

/// A 429 that does not say how long to wait must stop the run, not start a sequence of
/// blind sleeps that ends in the same failure minutes later.
#[test]
fn a_throttle_with_no_intelligible_wait_stops_rather_than_sleeping() {
    let (url, count, _) = lookup::serve(|_, _| {
        Reply::retry(
            r#"{"detail":"Request was throttled. Rate limit exceeded: 5/min."}"#,
            None,
        )
    });
    let d = TempDir::new("cl-429-blind");
    let cfg = lookup::config(&d, "");
    let p = fixture(&d, "brief.txt", "Doe v. Roe, 410 U.S. 999 (1973).\n");
    let started = Instant::now();
    let o = lookup::recite_with_key(&["--config", &cfg, &p], Some("k"), Some(&url));
    let err = stderr(&o);
    assert_eq!(code(&o), 2, "{}\n{err}", stdout(&o));
    assert!(err.contains("did not say for how long"), "{err}");
    assert!(err.contains("Rate limit exceeded: 5/min."), "{err}");
    assert_eq!(count.load(atomic::Ordering::SeqCst), 1);
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "it slept instead of stopping"
    );
}

#[test]
fn a_wait_longer_than_the_budget_stops_immediately() {
    let (url, count, _) =
        lookup::serve(|_, _| Reply::retry(r#"{"wait_until":"2099-01-01T00:00:00Z"}"#, None));
    let d = TempDir::new("cl-429-budget");
    let cfg = lookup::config(&d, "max_wait_ms = 10\n");
    let p = fixture(&d, "brief.txt", "Doe v. Roe, 410 U.S. 999 (1973).\n");
    let started = Instant::now();
    let o = lookup::recite_with_key(&["--config", &cfg, &p], Some("k"), Some(&url));
    let err = stderr(&o);
    assert_eq!(code(&o), 2, "{err}");
    assert!(err.contains("rate limited"), "{err}");
    assert!(err.contains("max_wait_ms"), "{err}");
    assert_eq!(count.load(atomic::Ordering::SeqCst), 1);
    assert!(started.elapsed() < Duration::from_secs(20));
}

/// A configuration file can arrive with a repository the user merely lints, so it must
/// not be able to name the host the credential is sent to.
#[test]
fn a_config_file_cannot_redirect_the_credential() {
    let (url, count, _) = lookup::serve(|req, _| lookup::answer_batch(req));
    let d = TempDir::new("cl-redirect");
    let cfg = lookup::config(&d, &format!("url = \"{url}\"\n"));
    let p = fixture(&d, "brief.txt", "Roe v. Wade, 410 U.S. 113 (1973).\n");
    // No COURT_LISTENER_URL: the endpoint would have to come from the config file.
    let o = lookup::recite_with_key(&["--config", &cfg, &p], Some("secret-token"), None);
    let err = stderr(&o);
    assert_eq!(code(&o), 2, "{}\n{err}", stdout(&o));
    assert!(err.contains("refusing to send"), "{err}");
    assert!(err.contains("COURT_LISTENER_URL"), "{err}");
    assert!(!err.contains("secret-token"), "{err}");
    assert_eq!(
        count.load(atomic::Ordering::SeqCst),
        0,
        "nothing may be sent"
    );

    // The same endpoint named by the environment is obeyed.
    let o = lookup::recite_with_key(&["--config", &cfg, &p], Some("secret-token"), Some(&url));
    assert_eq!(code(&o), 0, "{}\n{}", stdout(&o), stderr(&o));
    assert_eq!(count.load(atomic::Ordering::SeqCst), 1);
}

#[test]
fn plain_http_off_loopback_is_refused() {
    let d = TempDir::new("cl-http");
    let cfg = lookup::config(&d, "");
    let p = fixture(&d, "brief.txt", "Roe v. Wade, 410 U.S. 113 (1973).\n");
    let o = lookup::recite_with_key(
        &["--config", &cfg, &p],
        Some("k"),
        Some("http://courtlistener.example/api/"),
    );
    assert_eq!(code(&o), 2, "{}", stdout(&o));
    assert!(stderr(&o).contains("plain HTTP"), "{}", stderr(&o));
}

#[test]
fn a_server_that_does_not_answer_is_a_tool_error_that_names_the_endpoint() {
    // A closed port: the connection is refused immediately.
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", l.local_addr().unwrap());
    drop(l);
    let d = TempDir::new("cl-refused");
    let cfg = lookup::config(&d, "timeout_ms = 2000\n");
    let p = fixture(&d, "brief.txt", "Roe v. Wade, 410 U.S. 113 (1973).\n");
    let o = lookup::recite_with_key(&["--config", &cfg, &p], Some("k"), Some(&url));
    let err = stderr(&o);
    assert_eq!(code(&o), 2, "{}", stdout(&o));
    assert!(err.contains("CourtListener lookup failed"), "{err}");
    assert!(err.contains(&url), "the endpoint is named: {err}");
}

/// A server that accepts the connection and then says nothing must hit the timeout
/// rather than hanging the run.
#[test]
fn the_request_timeout_is_enforced() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    thread::spawn(move || {
        let mut held = Vec::new();
        for stream in listener.incoming() {
            // Accept and never answer.
            match stream {
                Ok(s) => held.push(s),
                Err(_) => break,
            }
        }
    });
    let d = TempDir::new("cl-timeout");
    let cfg = lookup::config(&d, "timeout_ms = 1500\n");
    let p = fixture(&d, "brief.txt", "Roe v. Wade, 410 U.S. 113 (1973).\n");
    let started = Instant::now();
    let o = lookup::recite_with_key(&["--config", &cfg, &p], Some("k"), Some(&url));
    let err = stderr(&o);
    assert_eq!(code(&o), 2, "{}\n{err}", stdout(&o));
    assert!(err.contains("within 1500 ms"), "{err}");
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "the timeout did not fire"
    );
}

#[test]
fn lookup_reports_a_case_name_that_is_not_the_one_at_the_citation() {
    let (url, _, _) = lookup::serve(|req, _| lookup::answer_batch(req));
    let d = TempDir::new("cl-name");
    let cfg = lookup::config(&d, "");
    // A real page belonging to another case, which is what an invented citation looks
    // like; then the same case under an abbreviated name, which is what a correct one
    // looks like; then a short form, which carries no case name to compare.
    let p = fixture(
        &d,
        "brief.txt",
        "Plessy v. Ferguson, 347 U.S. 483 (1954). Brown v. Bd. of Educ., 347 U.S. 483 (1954). \
         Roe v. Wade, 410 U.S. 113 (1973). Roe, 410 U.S. at 120.\n",
    );
    let o = lookup::recite_with_key(&["--config", &cfg, &p], Some("test-key"), Some(&url));
    let out = stdout(&o);
    assert_eq!(code(&o), 0, "{out}\n{}", stderr(&o));
    assert_eq!(out.matches("lookup-case-name-mismatch").count(), 1, "{out}");
    assert!(
        out.contains(
            "CourtListener records 347 U.S. 483 as Brown v. Board of Education, not Plessy v. Ferguson"
        ),
        "{out}"
    );
    assert!(out.contains("| Plessy v. Ferguson\n"), "{out}");
    assert!(
        out.contains("CourtListener \u{2014} verification \u{2014} case name"),
        "{out}"
    );
    // Nothing more left the machine for it: the same one request, the same lines.
    let o = lookup::recite_with_key(
        &["--config", &cfg, "--format", "json", &p],
        Some("test-key"),
        Some(&url),
    );
    let v = json(&o);
    let names: Vec<&serde_json::Value> = v["files"][0]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["rule"] == "lookup-case-name-mismatch")
        .collect();
    assert_eq!(names.len(), 1, "{v}");
    assert_eq!(names[0]["snippet"], "Plessy v. Ferguson");
    assert!(names[0]["suggestion"].is_null(), "{}", names[0]);
}

#[test]
fn explain_and_list_rules_describe_the_lookup_rules() {
    let o = recite(&["--explain", "lookup-not-found", "--no-config"]);
    assert_eq!(code(&o), 0);
    let out = stdout(&o);
    assert!(out.contains("CourtListener"), "{out}");
    assert!(out.contains("COURT_LISTENER_API_KEY"), "{out}");
    assert!(!out.contains("[schema_rules]"), "{out}");
    let o = recite(&["--list-rules", "--no-config"]);
    assert!(stdout(&o).contains("lookup-year-mismatch"));
    assert!(stdout(&o).contains("CourtListener"));
    // The JSON marks them, so a consumer need not match on the id prefix.
    let o = recite(&["--list-rules", "--format", "json", "--no-config"]);
    let v = json(&o);
    let r = v["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "lookup-not-found")
        .unwrap();
    assert_eq!(r["source"], "courtlistener");
    let ordinary = v["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "reporter-unknown")
        .unwrap();
    assert!(ordinary["source"].is_null(), "{ordinary}");
}

/// The lookup rules report a database, not a manual, so they are absent from a Canadian
/// document and cannot be renumbered as though the McGill Guide stated them.
#[test]
fn lookup_rules_do_not_exist_under_mcgill() {
    let o = recite(&[
        "--list-rules",
        "--format",
        "json",
        "--schema",
        "mcgill",
        "--no-config",
    ]);
    let v = json(&o);
    assert!(
        !v["rules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "lookup-not-found"),
        "a Canadian document has no CourtListener rules"
    );
    let d = TempDir::new("cl-renumber");
    let cfg = fixture(
        &d,
        "recite.toml",
        "[schema_rules]\n\"lookup-not-found\" = \"n/a\"\n",
    );
    let p = fixture(&d, "brief.txt", "Roe v. Wade, 410 U.S. 113 (1973).\n");
    let o = recite(&["--config", &cfg, &p]);
    assert_eq!(code(&o), 2);
    assert!(stderr(&o).contains("cannot renumber"), "{}", stderr(&o));
}

// ---------------------------------------------------------------------------
// Mandatory and persuasive authority, and the table of authorities
// ---------------------------------------------------------------------------

/// A brief citing, in order: the Supreme Court, a sister circuit, the home circuit, a
/// district court, the forum state's high court, and two provisions.
const AUTHORITIES: &str =
    "The right is settled. Roe v. Wade, 410 U.S. 113, 164 (1973). Id. at 165.\n\n\
    The Seventh Circuit disagrees. Doe v. Roe, 400 F.3d 100, 105 (7th Cir. 2005).\n\n\
    Our own circuit has held otherwise. Smith v. Jones, 300 F.3d 1, 4 (9th Cir. 2002).\n\n\
    The court below relied on Alpha v. Beta, 100 F. Supp. 2d 1 (N.D. Cal. 2000), and on \
    Gamma v. Delta, 5 Cal. 5th 1 (Cal. 2018).\n\n\
    The claim arises under 42 U.S.C. \u{a7} 1983 and 17 C.F.R. \u{a7} 240.10b-5.\n";

fn authority_config(d: &TempDir, forum: Option<&str>) -> String {
    let body = match forum {
        Some(f) => format!("[options]\ncurrent_year = 2026\n\n[authority]\ncourt = \"{f}\"\n"),
        None => "[options]\ncurrent_year = 2026\n".to_string(),
    };
    fixture(d, "recite.toml", &body)
}

#[test]
fn the_rule_is_silent_until_a_forum_is_named() {
    let d = TempDir::new("auth-silent");
    let p = fixture(&d, "brief.txt", AUTHORITIES);
    let none = authority_config(&d, None);
    let o = recite(&["--config", &none, &p]);
    assert!(
        !stdout(&o).contains("authority-persuasive"),
        "{}",
        stdout(&o)
    );
    let ninth = authority_config(&d, Some("9th Cir."));
    let o = recite(&["--config", &ninth, &p]);
    assert!(
        stdout(&o).contains("authority-persuasive"),
        "{}",
        stdout(&o)
    );
}

#[test]
fn the_same_brief_is_graded_differently_in_different_forums() {
    let d = TempDir::new("auth-forums");
    let p = fixture(&d, "brief.txt", AUTHORITIES);
    let persuasive_in = |forum: &str| -> Vec<String> {
        let cfg = authority_config(&d, Some(forum));
        let o = recite(&["--config", &cfg, "--format", "json", &p]);
        let v = json(&o);
        v["files"][0]["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["rule"] == "authority-persuasive")
            .map(|d| d["snippet"].as_str().unwrap().to_string())
            .collect()
    };

    // In the Ninth Circuit: the Seventh Circuit and the district court are persuasive.
    // The Supreme Court binds it; so does its own circuit; California's high court binds
    // it on California law, which is conditional rather than persuasive.
    let ninth = persuasive_in("9th Cir.");
    assert_eq!(ninth.len(), 2, "{ninth:#?}");
    assert!(ninth.iter().any(|s| s.contains("7th Cir.")), "{ninth:#?}");
    assert!(
        ninth.iter().any(|s| s.contains("F. Supp. 2d")),
        "{ninth:#?}"
    );

    // In the Seventh Circuit the two circuits swap places.
    let seventh = persuasive_in("7th Cir.");
    assert!(
        seventh.iter().any(|s| s.contains("9th Cir.")),
        "{seventh:#?}"
    );
    assert!(
        !seventh.iter().any(|s| s.contains("7th Cir.")),
        "{seventh:#?}"
    );

    // In a California state court every federal court below the Supreme Court is
    // persuasive, including the circuit California sits in.
    let state = persuasive_in("Cal. Ct. App.");
    assert!(state.iter().any(|s| s.contains("9th Cir.")), "{state:#?}");
    assert!(state.iter().any(|s| s.contains("7th Cir.")), "{state:#?}");
    assert!(
        state.iter().any(|s| s.contains("F. Supp. 2d")),
        "{state:#?}"
    );
    // But its own high court binds it, and so does the Supreme Court.
    assert!(!state.iter().any(|s| s.contains("Cal. 5th")), "{state:#?}");
    assert!(!state.iter().any(|s| s.contains("U.S.")), "{state:#?}");
}

#[test]
fn a_finding_says_why_in_a_note() {
    let d = TempDir::new("auth-why");
    let cfg = authority_config(&d, Some("Cal."));
    let p = fixture(
        &d,
        "brief.txt",
        "Doe v. Roe, 400 F.3d 100 (9th Cir. 2005).\n",
    );
    let o = recite(&["--config", &cfg, &p]);
    let out = stdout(&o);
    assert!(out.contains("warning[authority-persuasive]"), "{out}");
    assert!(out.contains("judicial hierarchy"), "{out}");
    assert!(out.contains("9th Cir. does not bind Cal."), "{out}");
    assert!(out.contains("no other federal court"), "{out}");
}

#[test]
fn a_forum_that_cannot_be_placed_is_a_configuration_error() {
    let d = TempDir::new("auth-badforum");
    let p = fixture(&d, "brief.txt", AUTHORITIES);
    for (forum, expect) in [("Hogwarts", "not a court"), ("App. Div.", "hierarchy")] {
        let cfg = authority_config(&d, Some(forum));
        let o = recite(&["--config", &cfg, &p]);
        assert_eq!(code(&o), 2, "{forum}: {}", stdout(&o));
        let err = stderr(&o);
        assert!(err.contains("[authority] court"), "{forum}: {err}");
        assert!(err.contains(expect), "{forum}: {err}");
    }
}

#[test]
fn the_table_of_authorities_lists_and_grades_every_authority() {
    let d = TempDir::new("toa");
    let cfg = authority_config(&d, Some("9th Cir."));
    let p = fixture(&d, "brief.txt", AUTHORITIES);
    let o = recite(&["--config", &cfg, "--table-of-authorities", &p]);
    let out = stdout(&o);
    assert_eq!(code(&o), 0, "{out}\n{}", stderr(&o));
    assert!(out.contains("TABLE OF AUTHORITIES"), "{out}");
    assert!(out.contains("authority as it stands in 9th Cir."), "{out}");
    assert!(out.contains("Cases"), "{out}");
    assert!(out.contains("Statutes and Regulations"), "{out}");
    // Alphabetical by case name, with the pincite left off the entry.
    let cases: Vec<&str> = out
        .lines()
        .skip_while(|l| !l.starts_with("Cases"))
        .skip(1)
        .take_while(|l| {
            l.trim_start()
                .starts_with(|c: char| c.is_ascii_alphanumeric())
        })
        .collect();
    assert!(cases[0].contains("Alpha v. Beta"), "{cases:#?}");
    assert!(cases[1].contains("Doe v. Roe"), "{cases:#?}");
    assert!(
        cases[1].contains("400 F.3d 100 (7th Cir. 2005)") && !cases[1].contains("105"),
        "the entry carries no pincite: {cases:#?}"
    );
    assert!(
        cases.iter().any(|l| l.contains("Roe v. Wade")),
        "{cases:#?}"
    );
    // The grades.
    assert!(
        cases
            .iter()
            .any(|l| l.contains("Roe v. Wade") && l.contains("Mandatory")),
        "{cases:#?}"
    );
    assert!(
        cases
            .iter()
            .any(|l| l.contains("7th Cir.") && l.contains("Persuasive")),
        "{cases:#?}"
    );
    assert!(
        cases
            .iter()
            .any(|l| l.contains("Gamma") && l.contains("Conditional")),
        "{cases:#?}"
    );
    assert!(out.contains("2 bind 9th Cir."), "{out}");
    // Findings are not printed in this mode: the table is a document, not a report.
    assert!(!out.contains("authority-persuasive"), "{out}");
    assert!(!out.contains("warning["), "{out}");
}

#[test]
fn the_table_of_authorities_without_a_forum_has_no_authority_column() {
    let d = TempDir::new("toa-noforum");
    let cfg = authority_config(&d, None);
    let p = fixture(&d, "brief.txt", AUTHORITIES);
    let o = recite(&["--config", &cfg, "--toa", &p]);
    let out = stdout(&o);
    assert_eq!(code(&o), 0, "{out}");
    assert!(out.contains("TABLE OF AUTHORITIES"), "{out}");
    assert!(!out.contains("Mandatory"), "{out}");
    assert!(!out.contains("Persuasive"), "{out}");
    assert!(
        out.contains("Name your court with [authority] court"),
        "{out}"
    );
}

#[test]
fn the_table_of_authorities_as_json() {
    let d = TempDir::new("toa-json");
    let cfg = authority_config(&d, Some("9th Cir."));
    let p = fixture(&d, "brief.txt", AUTHORITIES);
    let o = recite(&["--config", &cfg, "--format", "json", "--toa", &p]);
    let v = json(&o);
    let t = &v["tables"][0];
    assert_eq!(t["forum"], "9th Cir.");
    let cases = t["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["title"] == "Cases")
        .unwrap();
    let entries = cases["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 5, "{entries:#?}");
    let roe = entries
        .iter()
        .find(|e| e["citation"].as_str().unwrap().contains("Roe v. Wade"))
        .unwrap();
    assert_eq!(roe["authority"]["level"], "mandatory");
    assert!(!roe["authority"]["reason"].as_str().unwrap().is_empty());
    // Cited once; the `Id.` after it stands for the same authority and is not counted
    // a second time.
    assert_eq!(roe["count"], 1);
    assert!(roe["locations"].as_array().unwrap()[0]
        .as_str()
        .unwrap()
        .starts_with("paragraph"));
}

#[test]
fn the_table_of_authorities_reads_stdin_and_a_directory() {
    let d = TempDir::new("toa-inputs");
    authority_config(&d, Some("9th Cir."));
    let o = with_stdin(
        &["--stdin", "--no-config", "--table-of-authorities"],
        "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).\n",
    );
    assert_eq!(o.status.code(), Some(0), "{}", stdout(&o));
    assert!(stdout(&o).contains("Doe v. Roe"), "{}", stdout(&o));

    d.write("a.txt", "Roe v. Wade, 410 U.S. 113 (1973).\n");
    d.write("b.txt", "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).\n");
    let o = recite(&["--toa", d.path().to_str().unwrap()]);
    let out = stdout(&o);
    // One table per file, in path order.
    assert_eq!(out.matches("TABLE OF AUTHORITIES").count(), 2, "{out}");
    assert!(out.find("a.txt") < out.find("b.txt"), "{out}");
    assert!(
        out.contains("Mandatory") && out.contains("Persuasive"),
        "{out}"
    );
}

#[test]
fn citations_lists_every_citation_with_its_parts_and_authority() {
    let o = with_stdin(
        &["--stdin", "--no-config", "--citations", "--format", "json"],
        "See Roe v. Wade, 410 U.S. 113, 164 (1973). Id. at 165.\n\n\
         Roe, 410 U.S. at 166; 42 U.S.C. \u{a7} 1983.\n",
    );
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let v = json(&o);
    let file = &v["files"][0];
    let cites = file["citations"].as_array().unwrap();
    let forms: Vec<&str> = cites.iter().map(|c| c["form"].as_str().unwrap()).collect();
    assert_eq!(forms, ["full", "id", "short", "full"]);
    assert_eq!(cites[0]["volume"], 410);
    assert_eq!(cites[0]["page"], 113);
    assert_eq!(cites[0]["pin_page"], 164);
    assert_eq!(cites[0]["year"], 1973);
    assert_eq!(cites[0]["file_start"], 4);
    // The short form on the next line is found by its offset in the input.
    assert_eq!(cites[2]["location"]["line"], 3);
    // `Id.` and the short form both stand for Roe.
    let roe = &cites[0]["authority"];
    assert_eq!(&cites[1]["authority"], roe);
    assert_eq!(&cites[2]["authority"], roe);
    let authorities = file["authorities"].as_array().unwrap();
    let a = &authorities[roe.as_u64().unwrap() as usize];
    assert!(
        a["citation"].as_str().unwrap().starts_with("Roe v. Wade"),
        "{a}"
    );
    assert_eq!(cites[3]["kind"], "statute");
    assert_eq!(cites[3]["section"], "1983");

    // The readable form is one line per citation, and a short form says what it means.
    let o = with_stdin(
        &["--stdin", "--no-config", "--citations"],
        "Roe v. Wade, 410 U.S. 113 (1973). Id. at 165.\n",
    );
    let out = stdout(&o);
    assert!(
        out.contains("case/full Roe v. Wade, 410 U.S. 113 (1973)"),
        "{out}"
    );
    assert!(out.contains("id/id Id. at 165  -> Roe v. Wade"), "{out}");
}

#[test]
fn citations_and_the_table_of_authorities_are_one_or_the_other() {
    let o = recite(&["--citations", "--toa", "--no-config", "x.txt"]);
    assert_eq!(code(&o), 2);
}

#[test]
fn an_unreadable_file_is_a_tool_error_in_table_mode_too() {
    let o = recite(&["--toa", "/nonexistent/path/brief.docx"]);
    assert_eq!(code(&o), 2);
    assert!(stderr(&o).contains("brief.docx"), "{}", stderr(&o));
}

#[test]
fn list_rules_and_explain_describe_the_authority_rule() {
    let o = recite(&["--explain", "authority-persuasive", "--no-config"]);
    assert_eq!(code(&o), 0);
    let out = stdout(&o);
    assert!(out.contains("judicial hierarchy"), "{out}");
    assert!(out.contains("[authority]"), "{out}");
    assert!(!out.contains("[schema_rules]"), "{out}");
    let o = recite(&["--list-rules", "--format", "json", "--no-config"]);
    let v = json(&o);
    let r = v["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "authority-persuasive")
        .unwrap();
    assert_eq!(r["source"], "hierarchy");
    assert_eq!(r["schema_rule"], "judicial hierarchy");
    // The hierarchy encoded is the American one.
    let o = recite(&[
        "--list-rules",
        "--format",
        "json",
        "--schema",
        "mcgill",
        "--no-config",
    ]);
    let v = json(&o);
    assert!(
        !v["rules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "authority-persuasive"),
        "the McGill Guide gets no American hierarchy"
    );
}

/// The corrected precedent rules, end to end. Each of these was wrong in the first cut
/// of the feature and would have told a lawyer something false.
#[test]
fn the_hierarchy_answers_the_hard_cases_correctly() {
    let d = TempDir::new("auth-hard");
    let level_of = |forum: &str, text: &str| -> String {
        let cfg = authority_config(&d, Some(forum));
        let p = fixture(&d, "brief.txt", text);
        let o = recite(&["--config", &cfg, "--format", "json", "--toa", &p]);
        let v: serde_json::Value = serde_json::from_str(&stdout(&o))
            .unwrap_or_else(|e| panic!("{forum}: {e}\n{}", stdout(&o)));
        v["tables"][0]["sections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["title"] == "Cases")
            .unwrap()["entries"][0]["authority"]["level"]
            .as_str()
            .unwrap_or("none")
            .to_string()
    };

    // Erie is decided by choice of law, not by geography: a federal court in California
    // routinely applies New York law.
    assert_eq!(
        level_of("N.D. Cal.", "Doe v. Roe, 400 N.E.2d 100 (N.Y. 2005).\n"),
        "conditional"
    );
    // Texas has two courts of last resort and neither reviews the other.
    assert_eq!(
        level_of(
            "Tex. Crim. App.",
            "Doe v. Roe, 400 S.W.3d 100 (Tex. 2005).\n"
        ),
        "conditional"
    );
    // The Federal Circuit hears every appeal from the Court of Federal Claims.
    assert_eq!(
        level_of("Fed. Cl.", "Doe v. Roe, 400 F.3d 100 (Fed. Cir. 2005).\n"),
        "mandatory"
    );
    // A Michigan panel is bound by a published decision of its own court.
    assert_eq!(
        level_of(
            "Mich. Ct. App.",
            "Doe v. Roe, 400 N.W.2d 100 (Mich. Ct. App. 2005).\n"
        ),
        "mandatory"
    );
    // A Texas court of appeals binds only the trial courts of its own district.
    assert_eq!(
        level_of(
            "Tex. Dist. Ct.",
            "Doe v. Roe, 400 S.W.3d 100 (Tex. App. 2005).\n"
        ),
        "conditional"
    );
    // A pre-1912 circuit court was a trial court, not the circuit it resembles.
    assert_eq!(
        level_of(
            "D. Mass.",
            "Folsom v. Marsh, 9 F. Cas. 342 (C.C.D. Mass. 1841).\n"
        ),
        "unknown"
    );
}

/// One decision cited to three reporters is one row, and one warning.
#[test]
fn a_parallel_citation_is_one_authority_end_to_end() {
    let d = TempDir::new("auth-parallel");
    let cfg = authority_config(&d, Some("9th Cir."));
    let p = fixture(
        &d,
        "brief.txt",
        "People v. Anderson, 6 Cal. 3d 628, 493 P.2d 880 (Cal. 1972).\n",
    );
    let o = recite(&["--config", &cfg, &p]);
    assert_eq!(
        stdout(&o).matches("authority-persuasive").count(),
        0,
        "a California high court is conditional in the Ninth Circuit, not persuasive: {}",
        stdout(&o)
    );
    let o = recite(&["--config", &cfg, "--toa", &p]);
    let out = stdout(&o);
    assert!(out.contains("1 authority."), "{out}");
    assert!(
        out.contains("6 Cal. 3d 628, 493 P.2d 880"),
        "both reporters on one row: {out}"
    );
}

/// A manual that does not state the rule makes the setting inert, not fatal.
#[test]
fn an_authority_forum_under_mcgill_is_ignored_rather_than_rejected() {
    let d = TempDir::new("auth-mcgill");
    let cfg = fixture(
        &d,
        "recite.toml",
        "[general]\nschema = \"mcgill\"\n\n[authority]\ncourt = \"9th Cir.\"\n",
    );
    let p = fixture(&d, "factum.txt", "Bhasin v Hrynew, 2014 SCC 71.\n");
    let o = recite(&["--config", &cfg, &p]);
    assert_ne!(code(&o), 2, "{}\n{}", stdout(&o), stderr(&o));
    assert!(
        !stdout(&o).contains("authority-persuasive"),
        "{}",
        stdout(&o)
    );
}

/// A file that could not be read must be visible in table mode too.
#[test]
fn table_mode_names_the_files_it_could_not_read() {
    let d = TempDir::new("auth-unreadable");
    let good = fixture(&d, "good.txt", "Roe v. Wade, 410 U.S. 113 (1973).\n");
    let o = recite(&["--no-config", "--toa", &good, "/nonexistent/brief.docx"]);
    assert_eq!(code(&o), 2);
    let out = stdout(&o);
    assert!(out.contains("Roe v. Wade"), "{out}");
    assert!(out.contains("could not be read"), "{out}");
    assert!(out.contains("brief.docx"), "{out}");
    let o = recite(&[
        "--format",
        "json",
        "--no-config",
        "--toa",
        &good,
        "/nonexistent/brief.docx",
    ]);
    let v = json(&o);
    assert_eq!(v["failures"].as_array().unwrap().len(), 1, "{v}");
}

/// A configuration that cannot be read is an error before anything is written: a JSON
/// reader is never handed the head of a document and then nothing.
#[test]
fn a_broken_configuration_fails_the_run_before_any_output() {
    let d = TempDir::new("brokenconfig");
    d.write("a/brief.txt", "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).\n");
    d.write("b/recite.toml", "[severity\n");
    d.write("b/brief.txt", "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).\n");
    let dir = d.path().display().to_string();
    for args in [
        vec!["--format", "json", dir.as_str()],
        vec!["--citations", "--format", "json", dir.as_str()],
        vec!["--table-of-authorities", "--format", "json", dir.as_str()],
    ] {
        let o = recite(&args);
        assert_eq!(code(&o), 2, "{args:?}: {}", stderr(&o));
        assert_eq!(stdout(&o), "", "{args:?}");
        assert!(
            stderr(&o).contains("recite.toml"),
            "{args:?}: {}",
            stderr(&o)
        );
    }
}

#[test]
fn a_listing_of_many_files_is_in_path_order_and_names_what_it_could_not_read() {
    // More files than the parallel reader reads ahead of the writer, written out of
    // order.
    let d = TempDir::new("listing");
    for i in (0..1200).rev() {
        d.write(
            &format!("f{i:04}.txt"),
            &format!("Doe v. Roe, {} F.3d 100 (7th Cir. 2005).\n", i + 1),
        );
    }
    let missing = d.path().join("missing.txt").display().to_string();
    let o = recite(&[
        "--citations",
        "--format",
        "json",
        "--no-config",
        &d.path().display().to_string(),
        &missing,
    ]);
    assert_eq!(code(&o), 2, "a file that could not be read fails the run");
    let v = json(&o);
    let files = v["files"].as_array().unwrap();
    assert_eq!(files.len(), 1200);
    for (i, f) in files.iter().enumerate() {
        assert!(
            f["path"]
                .as_str()
                .unwrap()
                .ends_with(&format!("f{i:04}.txt")),
            "{i}: {}",
            f["path"]
        );
        assert_eq!(f["citations"][0]["volume"], i as u64 + 1);
    }
    assert_eq!(v["failures"].as_array().unwrap().len(), 1);

    // And the table of authorities, the same way.
    let o = recite(&[
        "--table-of-authorities",
        "--format",
        "json",
        "--no-config",
        &d.path().display().to_string(),
    ]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert_eq!(json(&o)["tables"].as_array().unwrap().len(), 1200);
}
