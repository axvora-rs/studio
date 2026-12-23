//! Shared page chrome and non-doctor/non-config pages.

use crate::constants::{COMMAND_REFERENCE, DOCTOR_CONTRACT, NAV, STYLE};
use crate::escape::{e, pre};
use crate::render::doctor::render_doctor_summary;
use crate::workbench::Workbench;
use crate::{config_edit::EditOutcome, doctor::load_doctor};

pub fn render_page(title: &str, body: &str, subtitle: Option<&str>) -> String {
    let nav: String = NAV
        .iter()
        .map(|(href, label)| format!(r#"<a href="{}">{}</a>"#, e(*href), e(*label)))
        .collect();
    let lede = subtitle
        .map(|s| format!(r#"<p class="lede">{}</p>"#, e(s)))
        .unwrap_or_default();
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} · AXVORA Studio</title>
<style>{STYLE}</style>
</head>
<body>
<header class="top">
  <p class="brand">AXVORA <span>/ STUDIO</span></p>
  <nav>{nav}</nav>
</header>
<main>
  <h1>{title_h}</h1>
  {lede}
  {body}
</main>
<footer>Optional, local-first workbench. Read-only by default; guarded editing is opt-in. No telemetry, no external assets.</footer>
</body>
</html>"#,
        title = e(title),
        title_h = e(title),
    )
}

pub fn card(title: &str, body: &str, tone: &str) -> String {
    format!(
        r#"<section class="card {}"><h2>{}</h2>{}</section>"#,
        e(tone),
        e(title),
        body
    )
}

pub fn render_not_found(path: &str) -> String {
    let body = format!(
        r#"<p>No page at <code>{}</code>.</p>
<p>Try the <a href="/">overview</a> or the <a href="/commands">CLI reference</a>.</p>"#,
        e(path)
    );
    render_page("Not found", &body, None)
}

pub fn render_error_page(title: &str, message: &str) -> String {
    render_page(
        title,
        &format!(r#"<p class="error">{}</p>"#, e(message)),
        None,
    )
}

pub fn render_edit_outcome(outcome: &EditOutcome) -> String {
    let tone = if outcome.status == 200 {
        "pass"
    } else {
        "fail"
    };
    let mut parts = vec![format!("<p>{}</p>", e(&outcome.message))];
    if !outcome.diagnostics.is_empty() {
        parts.push("<h2>CLI diagnostics</h2>".to_owned());
        parts.push(pre(&outcome.diagnostics));
    }
    parts.push(r#"<p><a href="/config">Back to configuration</a></p>"#.to_owned());
    render_page(
        &outcome.title,
        &card(&outcome.title, &parts.join(""), tone),
        None,
    )
}

pub fn render_dashboard(workbench: &Workbench) -> String {
    let cli = match &workbench.cli {
        Some(path) => format!("<code>{}</code>", e(path.display().to_string())),
        None => r#"<span class="error">not found</span>"#.to_owned(),
    };
    let view = load_doctor(workbench);
    let mode = if workbench.allow_edit {
        "Guarded editing enabled (--allow-edit): axvora.toml can be edited after CLI validation."
    } else {
        "Read-only: the workbench does not write project files (pass --allow-edit to edit axvora.toml)."
    };
    let edit_note = if workbench.allow_edit {
        "Edit axvora.toml on the configuration page; the CLI validates it first."
    } else {
        "Editing project configuration needs --allow-edit."
    };
    let body = format!(
        r#"
<dl class="facts">
  <div><dt>Project</dt><dd><code>{}</code></dd></div>
  <div><dt>AXVORA CLI</dt><dd>{cli}</dd></div>
  <div><dt>Mode</dt><dd>{}</dd></div>
</dl>
{}
{}"#,
        e(workbench.project_dir.display().to_string()),
        e(mode),
        render_doctor_summary(&view),
        card(
            "What you can do here",
            &format!(
                r#"<ul><li>Inspect doctor readiness and the service startup order.</li><li>Inspect <code>axvora.toml</code> and its validation on the <a href="/config">configuration</a> page.</li><li>Read the <code>new</code> command's options.</li><li>Review the CLI command list and the doctor JSON contract.</li></ul><p class="muted">{}</p>"#,
                e(edit_note)
            ),
            "plain",
        )
    );
    render_page(
        "Developer workbench",
        &body,
        Some("Inspect an AXVORA project using the CLI's own machine-readable output."),
    )
}

pub fn render_new_page(workbench: &Workbench) -> String {
    let result = workbench.run(&["new", "--help"]);
    let captured = if let Some(error) = &result.error {
        card(
            "CLI help",
            &format!(r#"<p class="error">{}</p>"#, e(error)),
            "fail",
        )
    } else if result.returncode == Some(0) {
        card(
            "CLI help",
            &format!(
                r#"<p class="muted">Captured from <code>{}</code>.</p>{}"#,
                e(result.command.join(" ")),
                pre(&result.stdout)
            ),
            "plain",
        )
    } else {
        card(
            "CLI help",
            &format!(
                r#"<p class="error">The CLI exited with code {}.</p>{}"#,
                e(result.returncode.map(|c| c.to_string()).unwrap_or_default()),
                pre(if result.stdout.is_empty() {
                    &result.stderr
                } else {
                    &result.stdout
                })
            ),
            "fail",
        )
    };
    let body = format!(
        r#"
{captured}
{}
{}"#,
        card(
            "Documented invocation",
            &pre(
                "axvora new <NAME> [--directory <DIRECTORY>] [--sqlite] [--runtime-path <RUNTIME_PATH>]"
            ),
            "plain",
        ),
        card(
            "What this page does",
            "<p>It runs <code>axvora new --help</code> and shows the result. It does not create a project and it does not modify the current directory.</p>",
            "plain",
        )
    );
    render_page(
        "New project",
        &body,
        Some("The real options for axvora new, straight from the CLI."),
    )
}

pub fn render_commands_page(workbench: &Workbench) -> String {
    let rows: String = COMMAND_REFERENCE
        .iter()
        .map(|(name, description)| {
            format!(
                r#"<tr><th scope="row"><code>{}</code></th><td>{}</td></tr>"#,
                e(*name),
                e(*description)
            )
        })
        .collect();
    let help_result = workbench.run(&["--help"]);
    let help_block = if let Some(error) = &help_result.error {
        card(
            "Live CLI help",
            &format!(
                r#"<p class="error">{}</p><p class="muted">The reference below is documented, not captured.</p>"#,
                e(error)
            ),
            "fail",
        )
    } else if help_result.returncode == Some(0) {
        card(
            "Live CLI help",
            &format!(
                r#"<p class="muted">Captured from <code>{}</code>.</p>{}"#,
                e(help_result.command.join(" ")),
                pre(&help_result.stdout)
            ),
            "plain",
        )
    } else {
        card(
            "Live CLI help",
            &format!(
                r#"<p class="error">The CLI exited with code {}.</p>{}"#,
                e(help_result
                    .returncode
                    .map(|c| c.to_string())
                    .unwrap_or_default()),
                pre(if help_result.stdout.is_empty() {
                    &help_result.stderr
                } else {
                    &help_result.stdout
                })
            ),
            "fail",
        )
    };
    let body = format!(
        r#"
{help_block}
{}
{}
{}"#,
        card(
            "Command reference",
            &format!(
                "<table><thead><tr><th>Command</th><th>Purpose</th></tr></thead><tbody>{rows}</tbody></table>"
            ),
            "plain",
        ),
        card(
            "axvora doctor --json contract",
            &format!(
                r#"{}<p class="muted">The workbench reads only these keys. A non-zero exit code still carries a report when checks fail.</p>"#,
                pre(DOCTOR_CONTRACT)
            ),
            "plain",
        ),
        card(
            "Scripting note",
            "<p>Only the doctor contract is consumed here. For other commands, prefer their documented <code>--json</code> flags over scraping human output.</p>",
            "plain",
        )
    );
    render_page(
        "CLI reference",
        &body,
        Some("Documented commands and the JSON contract the workbench relies on."),
    )
}
