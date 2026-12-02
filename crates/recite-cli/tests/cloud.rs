//! The command line reading documents out of Google Drive and Microsoft 365, end to end,
//! against a stand-in for both APIs on a loopback port.
//!
//! What matters here is what crosses the wire and what does not: the bearer goes to the
//! API host and not to the download host, a redirect is not followed with it, a folder is
//! walked like a directory, a refusal is a failure by name with exit 2, and a token is
//! never read from a config file. None of it touches the network.

#![expect(
    clippy::disallowed_methods,
    reason = "runs the built binary against a stand-in server on a loopback port"
)]

use std::collections::BTreeMap;
use std::io::BufReader;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};
use std::{fs, thread};

use recite_testkit::TempDir;

const BRIEF: &str =
    "Roe v. Wade, 410 U.S. 113, 999 (1973). See Doe v. Roe, 400 F.2d 100 (S.D.N.Y. 2005).\n";

/// One request the stand-in saw: the path with its query, and the Authorization header.
#[derive(Debug, Clone)]
struct Seen {
    path: String,
    auth: Option<String>,
}

/// A stand-in for Drive and Graph: routes by path prefix, records what it was asked and
/// by whom. `answer(path) -> (status, content type, body, extra headers)`.
fn serve(
    answer: impl Fn(&str) -> (u16, &'static str, Vec<u8>, Vec<(String, String)>) + Send + Sync + 'static,
) -> (String, Arc<Mutex<Vec<Seen>>>) {
    use std::fmt::Write as _;

    use std::io::{BufRead, Read, Write};

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let base = format!(
        "http://{}",
        listener
            .local_addr()
            .expect("a bound listener has an address")
    );
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s2 = seen.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().expect("clone the connection"));
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() || line.is_empty() {
                continue;
            }
            let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
            let mut auth = None;
            let mut length = 0usize;
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                let lower = line.to_ascii_lowercase();
                if let Some(v) = lower.strip_prefix("authorization:") {
                    auth = Some(v.trim().to_string());
                }
                if let Some(v) = lower.strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; length];
            reader.read_exact(&mut body).ok();
            s2.lock()
                .expect("no thread panicked holding it")
                .push(Seen {
                    path: path.clone(),
                    auth,
                });
            let (status, ctype, body, extra) = answer(&path);
            let mut head = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n",
                body.len()
            );
            for (k, v) in extra {
                let _ = write!(head, "{k}: {v}\r\n");
            }
            head.push_str("\r\n");
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
            let _ = stream.flush();
        }
    });
    (base, seen)
}

fn json(status: u16, body: &str) -> (u16, &'static str, Vec<u8>, Vec<(String, String)>) {
    (
        status,
        "application/json",
        body.as_bytes().to_vec(),
        Vec::new(),
    )
}

fn bytes(body: &str) -> (u16, &'static str, Vec<u8>, Vec<(String, String)>) {
    (
        200,
        "application/octet-stream",
        body.as_bytes().to_vec(),
        Vec::new(),
    )
}

/// The binary, with every environment variable that could reach a network stripped, and
/// the ones under test set as asked, under a configuration that switches both sources
/// on — unless the test names its own `--config`, which then decides.
fn recite(args: &[&str], env: &[(&str, &str)]) -> Output {
    let dir = TempDir::new("cloud-on");
    let cfg = dir.path().join("recite.toml");
    fs::write(&cfg, "[connect]\ngoogle = true\nmicrosoft = true\n").expect("write the config");
    let mut all: Vec<&str> = Vec::new();
    if !args.contains(&"--config") {
        all.extend(["--config", cfg.to_str().expect("a temporary path is UTF-8")]);
    }
    all.extend_from_slice(args);
    recite_as(&all, env)
}

/// The binary exactly as asked: no configuration unless `args` names one.
fn recite_as(args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_recite"));
    for k in [
        "COURT_LISTENER_API_KEY",
        "COURT_LISTENER_URL",
        "RECITE_GOOGLE_TOKEN",
        "RECITE_MS_TOKEN",
        "RECITE_GOOGLE_API_URL",
        "RECITE_MS_GRAPH_URL",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "http_proxy",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        cmd.env_remove(k);
    }
    for (k, v) in env {
        cmd.env(k, v);
    }
    if !args.contains(&"--config") {
        cmd.arg("--no-config");
    }
    cmd.args(["--color", "never"]).args(args);
    cmd.output().expect("run recite")
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}
fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}
fn report(o: &Output) -> serde_json::Value {
    serde_json::from_str(&out(o)).unwrap_or_else(|e| panic!("not JSON: {e}\n{}", out(o)))
}

const DOC_ID: &str = "1Kx9AbCdEfGhIjKlMnOpQrStUvWxYz";

/// A Drive file as Drive answers for one: a head revision for a file with bytes, and only
/// a `version` for a Google-native file, which has none.
fn drive_file(id: &str, name: &str, mime: &str, size: Option<usize>) -> String {
    let size = size
        .map(|s| format!(r#","size":"{s}""#))
        .unwrap_or_default();
    let revision = if mime.starts_with("application/vnd.google-apps.") {
        r#""version":"41""#.to_string()
    } else {
        format!(r#""headRevisionId":"rev-{id}""#)
    };
    format!(
        r#"{{"id":"{id}","name":"{name}","mimeType":"{mime}"{size},"modifiedTime":"2026-09-23T14:02:11.000Z","lastModifyingUser":{{"displayName":"R. Okafor"}},"webViewLink":"https://drive.google.com/file/d/{id}/view",{revision}}}"#
    )
}

#[test]
fn a_google_drive_link_is_fetched_with_the_token_and_linted_with_its_provenance() {
    let (base, seen) = serve(|path| {
        if path.starts_with(&format!("/drive/v3/files/{DOC_ID}?fields=")) {
            json(
                200,
                &drive_file(DOC_ID, "brief.txt", "text/plain", Some(BRIEF.len())),
            )
        } else if path.starts_with(&format!("/drive/v3/files/{DOC_ID}?alt=media")) {
            bytes(BRIEF)
        } else {
            json(404, r#"{"error":{"message":"no such route"}}"#)
        }
    });
    let link = format!("https://drive.google.com/file/d/{DOC_ID}/view?usp=sharing");
    let o = recite(
        &["--format", "json", &link],
        &[
            ("RECITE_GOOGLE_TOKEN", "g-tok"),
            ("RECITE_GOOGLE_API_URL", &base),
        ],
    );
    assert_eq!(
        code(&o),
        1,
        "findings, so exit 1:\n{}\n{}",
        out(&o),
        err(&o)
    );
    let r = report(&o);
    let file = &r["files"][0];
    assert_eq!(file["path"], "brief.txt");
    assert!(file["diagnostics"].as_array().unwrap().len() >= 2, "{file}");
    assert_eq!(file["provenance"]["origin"], "google-drive");
    assert_eq!(file["provenance"]["revision"], format!("rev-{DOC_ID}"));
    assert_eq!(
        file["provenance"]["url"],
        format!("https://drive.google.com/file/d/{DOC_ID}/view")
    );
    assert!(file["provenance"]["fetched_at"]
        .as_str()
        .unwrap()
        .ends_with('Z'));
    assert_eq!(r["summary"]["unreadable_files"], 0);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "metadata, then the bytes: {seen:?}");
    assert!(
        seen.iter()
            .all(|s| s.auth.as_deref() == Some("bearer g-tok")),
        "{seen:?}"
    );
}

#[test]
fn a_sharepoint_link_is_resolved_through_graph_and_downloaded_without_the_token() {
    let base_cell: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let b2 = base_cell.clone();
    let (base, seen) = serve(move |path| {
        let base = b2.lock().unwrap().clone();
        if path.starts_with("/v1.0/shares/u!") && path.ends_with("/driveItem") {
            json(
                200,
                &format!(
                    r#"{{"id":"01ABC","name":"Reply.txt","size":{},"lastModifiedDateTime":"2026-09-22T17:41:03Z","lastModifiedBy":{{"user":{{"displayName":"Ana"}}}},"webUrl":"https://contoso.sharepoint.com/sites/L/Reply.txt","cTag":"c1","file":{{"mimeType":"text/plain"}},"parentReference":{{"driveId":"b!x","driveType":"documentLibrary","path":"/drives/b!x/root:/Matter%20123"}},"@microsoft.graph.downloadUrl":"{base}/dl/tempauth-xyz"}}"#,
                    BRIEF.len()
                ),
            )
        } else if path == "/dl/tempauth-xyz" {
            bytes(BRIEF)
        } else {
            json(404, "{}")
        }
    });
    *base_cell.lock().unwrap() = base.clone();
    let link = "https://contoso.sharepoint.com/:w:/r/sites/L/Shared%20Documents/Matter%20123/Reply.txt?d=1";
    let o = recite(
        &["--format", "json", link],
        &[
            ("RECITE_MS_TOKEN", "ms-tok"),
            ("RECITE_MS_GRAPH_URL", &base),
        ],
    );
    assert_eq!(code(&o), 1, "{}\n{}", out(&o), err(&o));
    let r = report(&o);
    assert_eq!(r["files"][0]["path"], "Matter 123/Reply.txt");
    assert_eq!(r["files"][0]["provenance"]["origin"], "sharepoint");
    assert_eq!(r["files"][0]["provenance"]["revision"], "c1");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(
        seen[0].auth.as_deref(),
        Some("bearer ms-tok"),
        "Graph gets the token"
    );
    assert_eq!(seen[1].path, "/dl/tempauth-xyz");
    assert_eq!(
        seen[1].auth, None,
        "the pre-authenticated download does not: {seen:?}"
    );
}

#[test]
fn a_google_folder_is_walked_like_a_directory() {
    let folder = "0ABfolderfolderfolder";
    let sub = "0ABsubsubsubsubsubsub";
    let (base, seen) = serve(move |path| {
        let q = path.split("q=").nth(1).unwrap_or("").to_string();
        if path.starts_with(&format!("/drive/v3/files/{folder}?fields=")) {
            json(
                200,
                &drive_file(
                    folder,
                    "Matter 123",
                    "application/vnd.google-apps.folder",
                    None,
                ),
            )
        } else if path.starts_with("/drive/v3/files?q=") && q.contains(folder) {
            json(
                200,
                &format!(
                    r#"{{"files":[{},{},{},{}]}}"#,
                    drive_file("fA", "a.txt", "text/plain", Some(BRIEF.len())),
                    drive_file(sub, "Research", "application/vnd.google-apps.folder", None),
                    drive_file("fP", "order.pdf", "application/pdf", Some(10)),
                    drive_file(
                        "fX",
                        "model",
                        "application/vnd.google-apps.spreadsheet",
                        None
                    ),
                ),
            )
        } else if path.starts_with("/drive/v3/files?q=") && q.contains(sub) {
            json(
                200,
                &format!(
                    r#"{{"files":[{}]}}"#,
                    drive_file("fB", "b.txt", "text/plain", Some(BRIEF.len()))
                ),
            )
        } else if path.starts_with("/drive/v3/files/fA?alt=media")
            || path.starts_with("/drive/v3/files/fB?alt=media")
        {
            bytes(BRIEF)
        } else {
            json(
                404,
                &format!(r#"{{"error":{{"message":"no route for {path}"}}}}"#),
            )
        }
    });
    let link = format!("https://drive.google.com/drive/u/0/folders/{folder}");
    let o = recite(
        &["--format", "json", &link],
        &[
            ("RECITE_GOOGLE_TOKEN", "g"),
            ("RECITE_GOOGLE_API_URL", &base),
        ],
    );
    assert_eq!(code(&o), 1, "{}\n{}", out(&o), err(&o));
    let r = report(&o);
    let paths: Vec<&str> = r["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, vec!["Matter 123/Research/b.txt", "Matter 123/a.txt"]);
    assert_eq!(
        r["summary"]["unreadable_files"], 0,
        "a PDF and a spreadsheet are passed over, not failed"
    );
    let paths_seen: Vec<String> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|s| s.path.clone())
        .collect();
    assert!(
        !paths_seen
            .iter()
            .any(|p| p.contains("fP") || p.contains("fX")),
        "nothing unreadable is downloaded: {paths_seen:?}"
    );
}

#[test]
fn refusals_are_failures_by_name_and_exit_two() {
    let (base, _) = serve(|path| {
        if path.contains("noaccess") {
            json(
                403,
                r#"{"error":{"message":"The user does not have sufficient permissions"}}"#,
            )
        } else if path.contains("gone") {
            json(404, "{}")
        } else if path.contains("sheet") {
            json(
                200,
                &drive_file(
                    "sheet00000000",
                    "Damages model",
                    "application/vnd.google-apps.spreadsheet",
                    None,
                ),
            )
        } else if path.contains("redirected") {
            (
                302,
                "text/plain",
                Vec::new(),
                vec![("Location".into(), "https://evil.example/".into())],
            )
        } else if path.contains("huge") {
            json(
                200,
                &drive_file("huge000000000", "binder.txt", "text/plain", Some(500 << 20)),
            )
        } else {
            json(500, "{}")
        }
    });
    let d = TempDir::new("cloud-refusals");
    let local = d.path().join("ok.txt");
    fs::write(&local, "Nothing to see.\n").unwrap();
    let o = recite(
        &[
            "--format",
            "json",
            local.to_str().unwrap(),
            "https://docs.google.com/document/d/noaccess00000/edit",
            "https://docs.google.com/document/d/gone000000000/edit",
            "https://docs.google.com/document/d/sheet00000000/edit",
            "https://docs.google.com/document/d/redirected000/edit",
            "https://docs.google.com/document/d/huge000000000/edit",
            "https://example.com/brief.docx",
        ],
        &[
            ("RECITE_GOOGLE_TOKEN", "g"),
            ("RECITE_GOOGLE_API_URL", &base),
        ],
    );
    assert_eq!(code(&o), 2, "{}\n{}", out(&o), err(&o));
    let r = report(&o);
    assert_eq!(
        r["files"].as_array().unwrap().len(),
        1,
        "the local file still lints"
    );
    let failures: BTreeMap<String, String> = r["failures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["path"].as_str().unwrap().to_string(),
                f["error"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(failures.len(), 6, "{failures:?}");
    let get = |k: &str| {
        failures
            .iter()
            .find(|(p, _)| p.contains(k))
            .map(|(_, e)| e.as_str())
            .unwrap_or("")
    };
    assert!(
        get("noaccess").contains("do not have access"),
        "{failures:?}"
    );
    assert!(
        get("gone").contains("nothing is at that link"),
        "{failures:?}"
    );
    assert!(get("sheet").contains("Google Sheet"), "{failures:?}");
    assert!(get("redirected").contains("redirected"), "{failures:?}");
    assert!(
        get("huge").contains("over the") && get("huge").contains("limit"),
        "{failures:?}"
    );
    assert!(
        get("example.com").contains("not a Google Drive"),
        "{failures:?}"
    );
    let e = err(&o);
    assert!(e.contains("noaccess"), "stderr names each failure: {e}");
}

#[test]
fn a_missing_token_names_the_variable_and_nothing_is_contacted() {
    let (base, seen) = serve(|_| json(200, "{}"));
    let o = recite(
        &[
            "--format",
            "json",
            "https://docs.google.com/document/d/1234567890abc/edit",
        ],
        &[("RECITE_GOOGLE_API_URL", &base)],
    );
    assert_eq!(code(&o), 2, "{}", out(&o));
    let r = report(&o);
    let error = r["failures"][0]["error"].as_str().unwrap();
    assert!(
        error.contains("RECITE_GOOGLE_TOKEN") && error.contains("gcloud"),
        "{error}"
    );
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn the_api_host_may_only_be_https_or_loopback_and_a_config_file_may_not_hold_a_token() {
    let o = recite(
        &["https://docs.google.com/document/d/1234567890abc/edit"],
        &[
            ("RECITE_GOOGLE_TOKEN", "g"),
            ("RECITE_GOOGLE_API_URL", "http://example.com"),
        ],
    );
    assert_eq!(code(&o), 2);
    assert!(
        err(&o).contains("RECITE_GOOGLE_API_URL") && err(&o).contains("loopback"),
        "{}",
        err(&o)
    );

    let d = TempDir::new("cloud-config");
    let cfg = d.path().join("recite.toml");
    fs::write(&cfg, "[connect]\ngoogle_token = \"never\"\n").unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_recite"))
        .args([
            "--config",
            cfg.to_str().unwrap(),
            "--color",
            "never",
            "x.txt",
        ])
        .output()
        .unwrap();
    assert_eq!(code(&o), 2);
    assert!(
        err(&o).contains("google_token") || err(&o).contains("unknown field"),
        "{}",
        err(&o)
    );

    fs::write(
        &cfg,
        "[connect]\nmicrosoft_graph = \"http://graph.example.com\"\n",
    )
    .unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_recite"))
        .args([
            "--config",
            cfg.to_str().unwrap(),
            "--color",
            "never",
            "x.txt",
        ])
        .output()
        .unwrap();
    assert_eq!(code(&o), 2);
    assert!(err(&o).contains("[connect] microsoft_graph"), "{}", err(&o));
    let _: PathBuf = cfg;
}

#[test]
fn a_config_file_cannot_send_the_token_to_a_host_it_names() {
    let d = TempDir::new("cloud-config-redirect");
    let cfg = d.path().join("recite.toml");
    // Accepted as a shape when the file is read; refused when a run would send a token
    // there, which is `recite-connect`'s decision, not the linter's.
    fs::write(
        &cfg,
        "[connect]\ngoogle = true\ngoogle_api = \"https://evil.example\"\n",
    )
    .unwrap();
    let o = recite(
        &[
            "--config",
            cfg.to_str().unwrap(),
            "https://docs.google.com/document/d/1234567890abc/edit",
        ],
        &[("RECITE_GOOGLE_TOKEN", "g-secret")],
    );
    assert_eq!(code(&o), 2, "{}", out(&o));
    let e = err(&o);
    assert!(
        e.contains("[connect] google_api") && e.contains("RECITE_GOOGLE_API_URL"),
        "{e}"
    );
    assert!(!e.contains("g-secret") && !out(&o).contains("g-secret"));
}

#[test]
fn an_oversized_download_is_refused_by_size_and_its_credential_is_not_printed() {
    let base_cell: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let b2 = base_cell.clone();
    let big = "x".repeat(4096);
    let (base, _) = serve(move |path| {
        let base = b2.lock().unwrap().clone();
        if path.starts_with("/v1.0/shares/u!") {
            // No size in the metadata, so the limit is only found by reading.
            json(
                200,
                &format!(
                    r#"{{"id":"01A","name":"binder.txt","webUrl":"https://contoso.sharepoint.com/b.txt","file":{{"mimeType":"text/plain"}},"parentReference":{{"driveId":"b!x","driveType":"documentLibrary"}},"@microsoft.graph.downloadUrl":"{base}/dl?UniqueId=1&tempauth=SECRET-TEMPAUTH"}}"#
                ),
            )
        } else if path.starts_with("/dl") {
            bytes(&big)
        } else {
            json(404, "{}")
        }
    });
    *base_cell.lock().unwrap() = base.clone();
    let d = TempDir::new("cloud-oversize");
    let cfg = d.path().join("recite.toml");
    fs::write(
        &cfg,
        "[general]\nmax_file_size = 1024\n[connect]\nmicrosoft = true\n",
    )
    .unwrap();
    let o = recite(
        &[
            "--format",
            "json",
            "--config",
            cfg.to_str().unwrap(),
            "https://contoso.sharepoint.com/:t:/r/sites/L/Shared%20Documents/binder.txt",
        ],
        &[("RECITE_MS_TOKEN", "m"), ("RECITE_MS_GRAPH_URL", &base)],
    );
    assert_eq!(code(&o), 2, "{}\n{}", out(&o), err(&o));
    let all = format!("{}{}", out(&o), err(&o));
    assert!(
        !all.contains("SECRET-TEMPAUTH"),
        "the credential leaked:\n{all}"
    );
    let r = report(&o);
    let error = r["failures"][0]["error"].as_str().unwrap();
    assert!(
        error.contains("larger than the 1024 byte limit"),
        "refused by size, not as a network failure: {error}"
    );
}

#[test]
fn both_sources_are_off_until_a_configuration_switches_them_on() {
    let (base, seen) = serve(|_| json(200, "{}"));
    let google = "https://docs.google.com/document/d/1234567890abc/edit";
    let sharepoint = "https://contoso.sharepoint.com/:w:/r/sites/L/Shared%20Documents/x.docx";
    let env = [
        ("RECITE_GOOGLE_TOKEN", "g"),
        ("RECITE_MS_TOKEN", "m"),
        ("RECITE_GOOGLE_API_URL", base.as_str()),
        ("RECITE_MS_GRAPH_URL", base.as_str()),
    ];
    // No configuration at all: both off, even with both tokens set.
    let o = recite_as(&["--format", "json", google, sharepoint], &env);
    assert_eq!(code(&o), 2, "{}", out(&o));
    let r = report(&o);
    let errors: Vec<&str> = r["failures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["error"].as_str().unwrap())
        .collect();
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(
        errors.iter().any(|e| e.contains("[connect] google = true")),
        "{errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("[connect] microsoft = true")),
        "{errors:?}"
    );
    assert!(
        seen.lock().unwrap().is_empty(),
        "nothing is contacted for a source that is off"
    );

    // One switched on, the other still off.
    let d = TempDir::new("cloud-google-only");
    let cfg = d.path().join("recite.toml");
    fs::write(&cfg, "[connect]\ngoogle = true\n").unwrap();
    let o = recite_as(
        &[
            "--format",
            "json",
            "--config",
            cfg.to_str().unwrap(),
            sharepoint,
        ],
        &env,
    );
    assert_eq!(code(&o), 2);
    assert!(report(&o)["failures"][0]["error"]
        .as_str()
        .unwrap()
        .contains("[connect] microsoft = true"));
    assert!(seen.lock().unwrap().is_empty());
}
