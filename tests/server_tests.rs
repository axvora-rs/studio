//! Port of the Python workbench tests.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::collapsible_if)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use axvora_studio::cli::{CliResult, CliRunner, find_cli, run_cli};
use axvora_studio::config_edit::{apply_config_edit, resolve_config_target};
use axvora_studio::constants::{FORM, HTML, JSON, MAX_EDIT_BYTES};
use axvora_studio::dispatch::dispatch;
use axvora_studio::escape::{e, e_opt};
use axvora_studio::http::app;
use axvora_studio::origin::check_request_origin;
use axvora_studio::render::render_page;
use axvora_studio::workbench::Workbench;

const VALID_CONFIG: &str = "[application]\nname = \"shop\"\nenvironment = \"development\"\n";

fn fake_runner() -> CliRunner {
    Arc::new(|binary, args, _cwd, _timeout, _max_bytes| {
        let mut command = vec![
            binary
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "axvora".into()),
        ];
        command.extend(args.iter().map(|s| (*s).to_owned()));
        if args == ["doctor", "--json"] {
            return CliResult {
                command,
                returncode: Some(1),
                stdout: serde_json::json!({
                    "ok": false,
                    "checks": [
                        {
                            "name": "application-config",
                            "status": "failed",
                            "message": "bad <script>alert(1)</script>",
                            "remediation": "fix <b>this</b>",
                        },
                        {
                            "name": "service-graph",
                            "status": "passed",
                            "message": "1 service",
                        },
                    ],
                    "application": {
                        "name": "<unsafe&name>",
                        "environment": "test",
                        "services": 1,
                        "databases": 0,
                        "remote_services": 0,
                    },
                    "services": {"count": 1, "startup_order": ["<api>"]},
                })
                .to_string(),
                stderr: String::new(),
                error: None,
                truncated: false,
            };
        }
        if args == ["new", "--help"] {
            return CliResult {
                command,
                returncode: Some(0),
                stdout: "Usage: axvora new [OPTIONS] <NAME>\n".into(),
                stderr: String::new(),
                error: None,
                truncated: false,
            };
        }
        if args == ["--help"] {
            return CliResult {
                command,
                returncode: Some(0),
                stdout: "Usage: axvora <COMMAND>\n".into(),
                stderr: String::new(),
                error: None,
                truncated: false,
            };
        }
        CliResult {
            command,
            returncode: Some(0),
            stdout: String::new(),
            stderr: String::new(),
            error: None,
            truncated: false,
        }
    })
}

fn config_runner() -> CliRunner {
    Arc::new(|binary, args, _cwd, timeout, max_bytes| {
        let mut command = vec![
            binary
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "axvora".into()),
        ];
        command.extend(args.iter().map(|s| (*s).to_owned()));
        if args.len() >= 2 && args[0] == "config" && args[1] == "check" {
            let file_idx = args
                .iter()
                .position(|a| *a == "--file")
                .and_then(|i| i.checked_add(1));
            let Some(idx) = file_idx else {
                return CliResult {
                    command,
                    returncode: Some(1),
                    stdout: String::new(),
                    stderr: "missing --file".into(),
                    error: None,
                    truncated: false,
                };
            };
            let path = Path::new(args[idx]);
            let text = match std::fs::read_to_string(path) {
                Ok(text) => text,
                Err(err) => {
                    return CliResult {
                        command,
                        returncode: None,
                        stdout: String::new(),
                        stderr: String::new(),
                        error: Some(err.to_string()),
                        truncated: false,
                    };
                }
            };
            if text.contains("BROKEN") {
                return CliResult {
                    command,
                    returncode: Some(1),
                    stdout: String::new(),
                    stderr: format!(
                        "error: {}: invalid application TOML near line 2, column 8\n",
                        path.display()
                    ),
                    error: None,
                    truncated: false,
                };
            }
            return CliResult {
                command,
                returncode: Some(0),
                stdout: "+ Configuration valid\n".into(),
                stderr: String::new(),
                error: None,
                truncated: false,
            };
        }
        if args == ["doctor", "--json"] {
            return fake_runner()(binary, args, Path::new("."), timeout, max_bytes);
        }
        CliResult {
            command,
            returncode: Some(0),
            stdout: String::new(),
            stderr: String::new(),
            error: None,
            truncated: false,
        }
    })
}

fn workbench() -> Workbench {
    Workbench::new(
        PathBuf::from("/tmp/demo-project"),
        Some(PathBuf::from("/bin/axvora")),
    )
    .with_runner(fake_runner())
}

fn body_text(resp: axvora_studio::DispatchResponse) -> String {
    String::from_utf8_lossy(&resp.body).into_owned()
}

#[test]
fn test_escape_tags_quotes_and_ampersands() {
    assert_eq!(
        e(r#"<script>"x" & y</script>"#),
        "&lt;script&gt;&quot;x&quot; &amp; y&lt;/script&gt;"
    );
}

#[test]
fn test_escape_none_is_empty() {
    assert_eq!(e_opt(None), "");
}

#[test]
fn test_page_escapes_title_and_subtitle() {
    let page = render_page("<title>", "<p>trusted body</p>", Some("<sub>"));
    assert!(page.contains("<title>&lt;title&gt; · AXVORA Studio</title>"));
    assert!(page.contains("&lt;sub&gt;"));
    assert!(!page.contains("<sub>"));
    assert!(page.contains("<p>trusted body</p>"));
}

#[test]
fn test_unknown_route_is_404() {
    let resp = dispatch(&workbench(), "/missing");
    assert_eq!(resp.status, 404);
    assert_eq!(resp.content_type, HTML);
    assert!(String::from_utf8_lossy(&resp.body).contains("No page at"));
}

#[test]
fn test_healthz_is_json() {
    let resp = dispatch(&workbench(), "/healthz");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.content_type, JSON);
    let value: serde_json::Value = serde_json::from_slice(&resp.body).unwrap();
    assert_eq!(
        value,
        serde_json::json!({"ok": true, "service": "axvora-studio-workbench"})
    );
}

#[test]
fn test_doctor_page_escapes_every_dynamic_value() {
    let resp = dispatch(&workbench(), "/doctor");
    let text = String::from_utf8_lossy(&resp.body);
    assert_eq!(resp.status, 200);
    assert!(text.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!text.contains("<script>alert(1)</script>"));
    assert!(text.contains("&lt;unsafe&amp;name&gt;"));
    assert!(text.contains("&lt;api&gt;"));
    assert!(text.contains("&lt;b&gt;this&lt;/b&gt;"));
}

#[test]
fn test_doctor_nonzero_exit_is_reported_not_hidden() {
    let body = body_text(dispatch(&workbench(), "/doctor"));
    assert!(body.contains("exit code 1"));
}

#[test]
fn test_doctor_api_returns_report_even_when_ok_false() {
    let resp = dispatch(&workbench(), "/api/doctor");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.content_type, JSON);
    let value: serde_json::Value = serde_json::from_slice(&resp.body).unwrap();
    assert_eq!(value["ok"], false);
}

#[test]
fn test_doctor_api_without_cli_is_503() {
    let missing = Workbench::new(PathBuf::from("/tmp/demo-project"), None);
    let resp = dispatch(&missing, "/api/doctor");
    assert_eq!(resp.status, 503);
    assert_eq!(resp.content_type, JSON);
    let value: serde_json::Value = serde_json::from_slice(&resp.body).unwrap();
    assert!(value["error"].as_str().unwrap().contains("CLI not found"));
}

#[test]
fn test_doctor_page_without_cli_is_honest() {
    let missing = Workbench::new(PathBuf::from("/tmp/demo-project"), None);
    let body = body_text(dispatch(&missing, "/doctor"));
    assert!(body.contains("AXVORA CLI not found"));
}

#[test]
fn test_unparseable_doctor_json_is_502_and_shown_escaped() {
    let bad_runner: CliRunner = Arc::new(|_binary, _args, _cwd, _timeout, _max_bytes| CliResult {
        command: vec!["axvora".into(), "doctor".into(), "--json".into()],
        returncode: Some(0),
        stdout: "<not-json>".into(),
        stderr: String::new(),
        error: None,
        truncated: false,
    });
    let bad = Workbench::new(
        PathBuf::from("/tmp/demo-project"),
        Some(PathBuf::from("/bin/axvora")),
    )
    .with_runner(bad_runner);
    let api = dispatch(&bad, "/api/doctor");
    assert_eq!(api.status, 502);
    let value: serde_json::Value = serde_json::from_slice(&api.body).unwrap();
    assert!(value["error"].as_str().unwrap().contains("Could not parse"));
    let page = body_text(dispatch(&bad, "/doctor"));
    assert!(page.contains("&lt;not-json&gt;"));
    assert!(!page.contains("<not-json>"));
}

#[test]
fn test_new_page_renders_cli_help_escaped() {
    let text = body_text(dispatch(&workbench(), "/new"));
    assert!(text.contains("Usage: axvora new [OPTIONS] &lt;NAME&gt;"));
    assert!(text.contains("Documented invocation"));
}

#[test]
fn test_new_page_without_cli_falls_back_to_error_and_docs() {
    let missing = Workbench::new(PathBuf::from("/tmp/demo-project"), None);
    let text = body_text(dispatch(&missing, "/new"));
    assert!(text.contains("AXVORA CLI not found"));
    assert!(text.contains("Documented invocation"));
}

#[test]
fn test_commands_page_lists_reference_and_contract() {
    let text = body_text(dispatch(&workbench(), "/commands"));
    assert!(text.contains("axvora doctor --json contract"));
    assert!(text.contains("startup_order"));
    assert!(text.contains("<code>doctor</code>"));
}

#[test]
fn test_missing_binary_is_an_error_without_running() {
    let result = run_cli(None, &["doctor"], Path::new("."), 10, 100);
    assert!(result.error.is_some());
    assert!(!result.ran());
    assert!(result.error.unwrap().contains("CLI not found"));
}

#[test]
fn test_output_is_bounded() {
    // Use a POSIX shell oracle so the suite runs in a no-Python environment.
    let shell = which_shell();
    let result = run_cli(
        Some(&shell),
        &["-c", "printf '%0.sX' $(seq 1 5000)"],
        Path::new("."),
        10,
        100,
    );
    assert_eq!(result.returncode, Some(0));
    assert!(result.truncated);
    assert_eq!(result.stdout.len(), 100);
}

#[test]
fn test_timeout_is_reported() {
    let shell = which_shell();
    let result = run_cli(Some(&shell), &["-c", "sleep 2"], Path::new("."), 1, 100);
    assert!(result.returncode.is_none());
    assert!(result.error.unwrap().contains("timed out"));
}

#[test]
fn test_explicit_executable_wins() {
    let tmp = tempfile_dir();
    let binary = tmp.join("axvora");
    std::fs::write(&binary, "#!/bin/sh\nexit 0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&binary).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&binary, perms).unwrap();
    }
    assert_eq!(
        find_cli(Some(binary.to_str().unwrap()), &tmp),
        Some(binary.canonicalize().unwrap())
    );
}

#[test]
fn test_non_executable_is_not_used() {
    let tmp = tempfile_dir();
    let binary = tmp.join("axvora");
    std::fs::write(&binary, "not executable").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&binary).unwrap().permissions();
        perms.set_mode(0o644);
        std::fs::set_permissions(&binary, perms).unwrap();
    }
    assert_ne!(
        find_cli(Some(binary.to_str().unwrap()), &tmp),
        Some(binary.clone())
    );
}

#[tokio::test]
async fn test_get_healthz() {
    let router = app(workbench());
    let response = router
        .oneshot(
            Request::builder()
                .uri("/healthz")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get("x-content-type-options")
            .unwrap()
            .to_str()
            .unwrap()
            .contains("nosniff")
    );
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(value["ok"], true);
}

#[tokio::test]
async fn test_get_missing_is_404() {
    let router = app(workbench());
    let response = router
        .oneshot(
            Request::builder()
                .uri("/missing")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_post_is_405() {
    let router = app(workbench());
    let response = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/")
                .body(Body::from("x"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    let allow = response.headers().get("allow").unwrap().to_str().unwrap();
    assert!(allow.contains("GET"), "{allow}");
    assert!(allow.contains("HEAD"), "{allow}");
}

#[tokio::test]
async fn test_head_has_headers_but_no_body() {
    let router = app(workbench());
    let response = router
        .oneshot(
            Request::builder()
                .method("HEAD")
                .uri("/healthz")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.headers().get("content-length").is_some());
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert!(body.is_empty());
}

#[test]
fn test_loopback_hosts_accepted() {
    for host in ["127.0.0.1:8765", "localhost:8765", "[::1]:8765"] {
        assert!(check_request_origin(Some(host), None).is_none(), "{host}");
    }
}

#[test]
fn test_foreign_or_missing_host_rejected() {
    for host in [Some("attacker.example:8765"), Some("10.0.0.1:8765"), None] {
        assert!(check_request_origin(host, None).is_some(), "{host:?}");
    }
}

#[test]
fn test_origin_must_match_host() {
    assert!(check_request_origin(Some("127.0.0.1:8765"), Some("http://127.0.0.1:8765")).is_none());
    assert!(
        check_request_origin(Some("127.0.0.1:8765"), Some("http://attacker.example")).is_some()
    );
    assert!(check_request_origin(Some("127.0.0.1:8765"), Some("http://127.0.0.1:9999")).is_some());
    assert!(check_request_origin(Some("127.0.0.1:8765"), Some("https://127.0.0.1:8765")).is_some());
}

struct EditFixture {
    root: PathBuf,
    target: PathBuf,
    workbench: Workbench,
    _tmp: PathBuf,
}

impl EditFixture {
    fn new() -> Self {
        let root = tempfile_dir();
        let target = root.join("axvora.toml");
        std::fs::write(&target, VALID_CONFIG).unwrap();
        let workbench = Workbench::new(root.clone(), Some(PathBuf::from("/bin/axvora")))
            .with_runner(config_runner())
            .with_allow_edit(true);
        Self {
            root: root.clone(),
            target,
            workbench,
            _tmp: root,
        }
    }

    fn edit(&self, content: &str, path: &str, token: Option<&str>) -> axvora_studio::EditOutcome {
        let token = token.map(|t| t.to_owned()).unwrap_or_else(|| {
            self.workbench
                .issue_token()
                .unwrap_or_else(|error| panic!("issue confirmation token: {error}"))
        });
        apply_config_edit(&self.workbench, Some(path), Some(content), Some(&token))
    }

    fn leftover_temp_files(&self) -> Vec<String> {
        std::fs::read_dir(&self.root)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with('.') && n.ends_with(".tmp"))
            .collect()
    }
}

#[test]
fn test_valid_edit_updates_file_and_creates_backup() {
    let fx = EditFixture::new();
    let updated = VALID_CONFIG.replace("shop", "store");
    let outcome = fx.edit(&updated, "axvora.toml", None);
    assert_eq!(outcome.status, 200);
    assert!(outcome.wrote);
    assert_eq!(std::fs::read_to_string(&fx.target).unwrap(), updated);
    let backup = fx.root.join("axvora.toml.bak");
    assert!(backup.is_file());
    assert_eq!(std::fs::read_to_string(backup).unwrap(), VALID_CONFIG);
    assert!(fx.leftover_temp_files().is_empty());
}

#[test]
fn test_invalid_edit_rejected_with_cli_diagnostics() {
    let fx = EditFixture::new();
    let outcome = fx.edit("BROKEN = true\n", "axvora.toml", None);
    assert_eq!(outcome.status, 422);
    assert!(outcome.diagnostics.contains("invalid application TOML"));
    assert!(outcome.diagnostics.contains("axvora.toml"));
    assert_eq!(std::fs::read_to_string(&fx.target).unwrap(), VALID_CONFIG);
    assert!(!fx.root.join("axvora.toml.bak").exists());
    assert!(fx.leftover_temp_files().is_empty());
}

#[test]
fn test_path_traversal_and_absolute_paths_rejected() {
    let fx = EditFixture::new();
    for bad in [
        "../escape.toml",
        "sub/axvora.toml",
        "/etc/passwd",
        "other.toml",
    ] {
        assert!(resolve_config_target(&fx.root, Some(bad)).is_err(), "{bad}");
    }
    let outcome = fx.edit(VALID_CONFIG, "../escape.toml", None);
    assert_eq!(outcome.status, 400);
    assert_eq!(std::fs::read_to_string(&fx.target).unwrap(), VALID_CONFIG);
}

#[test]
fn test_symlink_escape_rejected() {
    let fx = EditFixture::new();
    let outside_dir = tempfile_dir();
    let outside = outside_dir.join("axvora.toml");
    std::fs::write(&outside, VALID_CONFIG).unwrap();
    std::fs::remove_file(&fx.target).unwrap();
    std::os::unix::fs::symlink(&outside, &fx.target).unwrap();
    assert!(resolve_config_target(&fx.root, Some("axvora.toml")).is_err());
    let outcome = fx.edit(&VALID_CONFIG.replace("shop", "evil"), "axvora.toml", None);
    assert_eq!(outcome.status, 400);
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), VALID_CONFIG);
}

#[test]
fn test_missing_wrong_and_replayed_tokens_rejected() {
    let fx = EditFixture::new();
    assert_eq!(
        apply_config_edit(&fx.workbench, Some("axvora.toml"), Some(VALID_CONFIG), None).status,
        403
    );
    assert_eq!(
        apply_config_edit(
            &fx.workbench,
            Some("axvora.toml"),
            Some(VALID_CONFIG),
            Some("not-a-token")
        )
        .status,
        403
    );
    let token = fx
        .workbench
        .issue_token()
        .unwrap_or_else(|error| panic!("issue confirmation token: {error}"));
    assert_eq!(
        fx.edit(
            &VALID_CONFIG.replace("shop", "store"),
            "axvora.toml",
            Some(&token)
        )
        .status,
        200
    );
    assert_eq!(
        fx.edit(VALID_CONFIG, "axvora.toml", Some(&token)).status,
        403
    );
}

#[test]
fn test_editing_is_disabled_without_the_flag() {
    let fx = EditFixture::new();
    let read_only = Workbench::new(fx.root.clone(), Some(PathBuf::from("/bin/axvora")))
        .with_runner(config_runner());
    let outcome = apply_config_edit(
        &read_only,
        Some("axvora.toml"),
        Some(VALID_CONFIG),
        Some(
            &read_only
                .issue_token()
                .unwrap_or_else(|error| panic!("issue confirmation token: {error}")),
        ),
    );
    assert_eq!(outcome.status, 403);
    assert!(outcome.message.contains("--allow-edit"));
}

#[test]
fn test_oversized_content_rejected() {
    let fx = EditFixture::new();
    let content = "x".repeat(MAX_EDIT_BYTES + 1);
    let outcome = fx.edit(&content, "axvora.toml", None);
    assert_eq!(outcome.status, 413);
    assert_eq!(std::fs::read_to_string(&fx.target).unwrap(), VALID_CONFIG);
}

#[test]
fn test_write_failure_leaves_no_partial_file() {
    let fx = EditFixture::new();
    // Simulate failure by targeting a non-writable directory via a custom path
    // that still resolves — use a read-only directory when possible.
    let token = fx
        .workbench
        .issue_token()
        .unwrap_or_else(|error| panic!("issue confirmation token: {error}"));
    // Make the project directory non-writable so atomic rename fails after validation.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&fx.root).unwrap().permissions();
        perms.set_mode(0o555);
        std::fs::set_permissions(&fx.root, perms).unwrap();
        let outcome = apply_config_edit(
            &fx.workbench,
            Some("axvora.toml"),
            Some(&VALID_CONFIG.replace("shop", "store")),
            Some(&token),
        );
        let mut perms = std::fs::metadata(&fx.root).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&fx.root, perms).unwrap();
        // On some systems creating temp in read-only dir fails at validate stage (503)
        // or write stage (500). Either way nothing should change the original.
        assert!(
            outcome.status == 500 || outcome.status == 503,
            "{}",
            outcome.status
        );
        assert_eq!(std::fs::read_to_string(&fx.target).unwrap(), VALID_CONFIG);
        assert!(fx.leftover_temp_files().is_empty());
    }
}

#[test]
fn test_config_page_escapes_file_contents() {
    let fx = EditFixture::new();
    std::fs::write(&fx.target, "</textarea><script>alert(1)</script>\n").unwrap();
    let resp = dispatch(&fx.workbench, "/config");
    let text = String::from_utf8_lossy(&resp.body);
    assert_eq!(resp.status, 200);
    assert!(!text.contains("<script>alert(1)</script>"));
    assert!(text.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(regex_contains_token(&text), "expected token field in form");
}

#[test]
fn test_read_only_page_has_no_edit_form() {
    let fx = EditFixture::new();
    let read_only = Workbench::new(fx.root.clone(), Some(PathBuf::from("/bin/axvora")))
        .with_runner(config_runner());
    let text = body_text(dispatch(&read_only, "/config"));
    assert!(text.contains("Editing is disabled"));
    assert!(!text.contains(r#"name="token""#));
}

#[tokio::test]
async fn test_form_token_round_trip() {
    let fx = EditFixture::new();
    let router = app(fx.workbench.clone());
    let page_resp = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/config")
                .header("host", "127.0.0.1:8765")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let page = String::from_utf8_lossy(&page_resp.into_body().collect().await.unwrap().to_bytes())
        .into_owned();
    let token = extract_token(&page).expect("token");
    let updated = VALID_CONFIG.replace("shop", "store");
    let body = urlencoding_form(&[
        ("token", token.as_str()),
        ("path", "axvora.toml"),
        ("content", updated.as_str()),
    ]);
    let response = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/config")
                .header("host", "127.0.0.1:8765")
                .header("content-type", FORM)
                .header("content-length", body.len().to_string())
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("Configuration saved"));
    assert_eq!(std::fs::read_to_string(&fx.target).unwrap(), updated);
}

#[tokio::test]
async fn test_post_without_token_is_403() {
    let fx = EditFixture::new();
    let router = app(fx.workbench.clone());
    let body = urlencoding_form(&[("path", "axvora.toml"), ("content", VALID_CONFIG)]);
    let response = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/config")
                .header("host", "127.0.0.1:8765")
                .header("content-type", FORM)
                .header("content-length", body.len().to_string())
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(std::fs::read_to_string(&fx.target).unwrap(), VALID_CONFIG);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_oversized_body_is_413_before_reading() {
    // Live TCP server: Content-Length over limit, no body bytes sent.
    let fx = EditFixture::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = app(fx.workbench.clone());
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let request = format!(
        "POST /config HTTP/1.1\r\nHost: {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n\r\n",
        addr,
        FORM,
        MAX_EDIT_BYTES + 1
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut buf = Vec::new();
    let _ = stream.read_to_end(&mut buf);
    let response = String::from_utf8_lossy(&buf);
    assert!(
        response.starts_with("HTTP/1.1 413") || response.contains(" 413 "),
        "{response}"
    );
}

#[tokio::test]
async fn test_foreign_host_header_is_403() {
    let fx = EditFixture::new();
    let router = app(fx.workbench.clone());
    let response = router
        .oneshot(
            Request::builder()
                .uri("/config")
                .header("host", "attacker.example")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_cross_origin_post_is_403() {
    let fx = EditFixture::new();
    let router = app(fx.workbench.clone());
    let response = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/config")
                .header("host", "127.0.0.1:8765")
                .header("origin", "http://attacker.example")
                .header("content-type", FORM)
                .header("content-length", "0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[test]
fn test_builtin_self_test_passes() {
    let status = Command::new(env!("CARGO_BIN_EXE_axvora-studio"))
        .arg("--self-test")
        .status()
        .unwrap();
    assert!(status.success());
}

fn which_shell() -> PathBuf {
    for name in ["/bin/sh", "/bin/bash", "sh"] {
        let candidate = PathBuf::from(name);
        if candidate.is_absolute() {
            if candidate.is_file() {
                return candidate;
            }
            continue;
        }
        if let Ok(output) = Command::new("which").arg(name).output() {
            if output.status.success() {
                let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
                if !path.is_empty() {
                    return PathBuf::from(path);
                }
            }
        }
    }
    panic!("POSIX shell not found");
}

fn tempfile_dir() -> PathBuf {
    let mut bytes = [0u8; 8];
    let _ = getrandom::fill(&mut bytes);
    let path = std::env::temp_dir().join(format!(
        "axvora-studio-test-{:016x}",
        u64::from_le_bytes(bytes)
    ));
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn extract_token(page: &str) -> Option<String> {
    let marker = r#"name="token" value=""#;
    let start = page.find(marker)? + marker.len();
    let end = page[start..].find('"')? + start;
    Some(page[start..end].to_owned())
}

fn regex_contains_token(text: &str) -> bool {
    text.contains(r#"name="token" value=""#)
}

fn urlencoding_form(pairs: &[(&str, &str)]) -> String {
    let mut ser = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        ser.append_pair(k, v);
    }
    ser.finish()
}
