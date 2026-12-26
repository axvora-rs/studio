//! Built-in rendering and escaping checks (`--self-test`).

use std::path::PathBuf;
use std::sync::Arc;

use crate::cli::{CliResult, CliRunner};
use crate::config_edit::{apply_config_edit, resolve_config_target};
use crate::constants::{HTML, JSON};
use crate::dispatch::dispatch;
use crate::escape::e;
use crate::origin::check_request_origin;
use crate::render::render_page;
use crate::workbench::Workbench;

fn fake_runner() -> CliRunner {
    Arc::new(|binary, args, _cwd, _timeout, _max_bytes| {
        let command = {
            let mut cmd = vec![
                binary
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "axvora".into()),
            ];
            cmd.extend(args.iter().map(|s| (*s).to_owned()));
            cmd
        };
        if args == ["doctor", "--json"] {
            return CliResult {
                command,
                returncode: Some(0),
                stdout: serde_json::json!({
                    "ok": true,
                    "checks": [{
                        "name": "self-test <check>",
                        "status": "passed",
                        "message": "escaped <script>alert(1)</script>"
                    }],
                    "application": {
                        "name": "<demo>",
                        "environment": "test",
                        "services": 1,
                        "databases": 0,
                        "remote_services": 0
                    },
                    "services": {"count": 1, "startup_order": ["<api>"]}
                })
                .to_string(),
                stderr: String::new(),
                error: None,
                truncated: false,
            };
        }
        if args == ["new", "--help"] || args == ["--help"] {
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

pub fn run_self_test() -> i32 {
    let mut checks: Vec<(&str, bool)> = Vec::new();

    checks.push((
        "escape quotes and tags",
        e(r#"<script>"x"&"#) == "&lt;script&gt;&quot;x&quot;&amp;",
    ));

    let page = render_page("<title>", "<p>body</p>", Some("<sub>"));
    checks.push((
        "page escapes title",
        page.contains("<title>&lt;title&gt; · AXVORA Studio</title>"),
    ));
    checks.push((
        "page escapes subtitle",
        page.contains("&lt;sub&gt;") && !page.contains("<sub>"),
    ));

    let workbench = Workbench::new(PathBuf::from("."), Some(PathBuf::from("/bin/axvora")))
        .with_runner(fake_runner());
    let doctor = dispatch(&workbench, "/doctor");
    let text = String::from_utf8_lossy(&doctor.body);
    checks.push((
        "doctor route is html",
        doctor.status == 200 && doctor.content_type == HTML,
    ));
    checks.push((
        "doctor output is escaped",
        text.contains("&lt;script&gt;alert(1)&lt;/script&gt;")
            && !text.contains("<script>alert(1)</script>"),
    ));
    checks.push((
        "doctor application is escaped",
        text.contains("&lt;demo&gt;") && !text.contains("<demo>"),
    ));
    checks.push((
        "unknown route is 404",
        dispatch(&workbench, "/nope").status == 404,
    ));
    checks.push((
        "healthz is json",
        dispatch(&workbench, "/healthz").status == 200,
    ));

    let api = dispatch(&workbench, "/api/doctor");
    let api_ok = api.status == 200
        && api.content_type == JSON
        && serde_json::from_slice::<serde_json::Value>(&api.body)
            .ok()
            .and_then(|v| v.get("ok").and_then(|o| o.as_bool()))
            == Some(true);
    checks.push(("doctor api is json", api_ok));

    let missing = Workbench::new(PathBuf::from("."), None);
    checks.push((
        "missing CLI is honest",
        dispatch(&missing, "/api/doctor").status == 503,
    ));
    checks.push((
        "loopback Host accepted",
        check_request_origin(Some("127.0.0.1:8765"), None).is_none(),
    ));
    checks.push((
        "non-loopback Host rejected",
        check_request_origin(Some("attacker.example:8765"), None).is_some(),
    ));
    checks.push((
        "cross-origin POST rejected",
        check_request_origin(Some("127.0.0.1:8765"), Some("http://attacker.example")).is_some(),
    ));

    let traversal_rejected =
        resolve_config_target(&PathBuf::from("."), Some("../escape.toml")).is_err();
    checks.push(("path traversal rejected", traversal_rejected));

    let token_check = workbench.issue_token().is_ok_and(|token| {
        workbench.consume_token(Some(&token)) && !workbench.consume_token(Some(&token))
    });
    checks.push(("confirmation token is single use", token_check));
    checks.push((
        "editing is opt-in",
        apply_config_edit(&workbench, Some("axvora.toml"), Some(""), None).status == 403,
    ));

    let mut failed = 0;
    for (name, passed) in &checks {
        println!("{} {name}", if *passed { "PASS" } else { "FAIL" });
        if !passed {
            failed += 1;
        }
    }
    println!(
        "{}/{} self-test checks passed",
        checks.len() - failed,
        checks.len()
    );
    if failed == 0 { 0 } else { 1 }
}
