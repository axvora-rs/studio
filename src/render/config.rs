//! Configuration inspection and edit-form rendering.

use crate::config_edit::{read_text_bounded, resolve_config_target};
use crate::constants::{ALLOWED_CONFIG_FILES, BACKUP_SUFFIX, MAX_EDIT_BYTES};
use crate::escape::{e, pre};
use crate::render::pages::{card, render_page};
use crate::workbench::Workbench;

pub fn render_config_page(workbench: &Workbench) -> String {
    let name = ALLOWED_CONFIG_FILES[0];
    let root = workbench
        .project_dir
        .canonicalize()
        .unwrap_or_else(|_| workbench.project_dir.clone());
    let mut path_note = String::new();
    let target = match resolve_config_target(&root, Some(name)) {
        Ok(path) => Some(path),
        Err(exc) => {
            path_note = exc.message;
            None
        }
    };

    let mut content = String::new();
    let mut truncated = false;
    let mut read_error: Option<String> = None;
    let exists = target.as_ref().is_some_and(|p| p.exists());
    if let Some(target) = target.as_ref()
        && exists
    {
        let (text, trunc, err) = read_text_bounded(target, MAX_EDIT_BYTES);
        content = text;
        truncated = trunc;
        read_error = err;
    }

    let validation = if exists {
        if let Some(target) = target.as_ref() {
            let check =
                workbench.run(&["config", "check", "--file", target.to_str().unwrap_or("")]);
            if let Some(error) = &check.error {
                card(
                    "Current validation",
                    &format!(r#"<p class="error">{}</p>"#, e(error)),
                    "fail",
                )
            } else if check.returncode == Some(0) {
                let output = check.stdout.trim();
                card(
                    "Current validation",
                    &format!(
                        r#"<p><span class="badge pass">valid</span></p>{}"#,
                        if output.is_empty() {
                            String::new()
                        } else {
                            pre(output)
                        }
                    ),
                    "pass",
                )
            } else {
                let diagnostics = {
                    let raw = if !check.stderr.trim().is_empty() {
                        check.stderr.trim()
                    } else {
                        check.stdout.trim()
                    };
                    if raw.is_empty() {
                        format!("exit code {}", check.returncode.unwrap_or(-1))
                    } else {
                        raw.to_owned()
                    }
                };
                card(
                    "Current validation",
                    &format!(
                        r#"<p><span class="badge fail">invalid</span></p>{}"#,
                        pre(&diagnostics)
                    ),
                    "fail",
                )
            }
        } else {
            card(
                "Current validation",
                &format!(
                    r#"<p class="muted">No {} in this project yet.</p>"#,
                    e(name)
                ),
                "plain",
            )
        }
    } else {
        card(
            "Current validation",
            &format!(
                r#"<p class="muted">No {} in this project yet.</p>"#,
                e(name)
            ),
            "plain",
        )
    };

    let inspection = if let Some(err) = &read_error {
        card(
            "Current file",
            &format!(
                r#"<p class="error">Could not read the file: {}</p>"#,
                e(err)
            ),
            "fail",
        )
    } else if exists {
        let note = if truncated {
            format!(r#"<p class="muted">Showing the first {MAX_EDIT_BYTES} bytes.</p>"#)
        } else {
            String::new()
        };
        card("Current file", &format!("{}{note}", pre(&content)), "plain")
    } else {
        card(
            "Current file",
            r#"<p class="muted">Not present.</p>"#,
            "plain",
        )
    };

    let editing = if !workbench.allow_edit {
        card(
            "Edit configuration",
            r#"<p class="muted">Editing is disabled. The workbench is read-only by default; restart it with <code>--allow-edit</code> to enable guarded edits.</p>"#,
            "plain",
        )
    } else if !path_note.is_empty() {
        card(
            "Edit configuration",
            &format!(r#"<p class="error">{}</p>"#, e(&path_note)),
            "fail",
        )
    } else if truncated {
        card(
            "Edit configuration",
            &format!(
                r#"<p class="error">The file exceeds the {MAX_EDIT_BYTES}-byte edit limit; edit it with a text editor.</p>"#
            ),
            "fail",
        )
    } else {
        match workbench.issue_token() {
            Ok(token) => card(
                "Edit configuration",
                &format!(
                    r#"<form method="post" action="/config">
  <input type="hidden" name="token" value="{}">
  <input type="hidden" name="path" value="{}">
  <p><label for="content">Proposed <code>{}</code></label></p>
  <textarea id="content" name="content" rows="24" spellcheck="false">{}</textarea>
  <p><button type="submit">Validate and save</button></p>
</form>
<p class="muted">The AXVORA CLI validates the content before anything is written.
The current file is copied to <code>{}</code> and replaced
atomically (temp file + rename).</p>"#,
                    e(&token),
                    e(name),
                    e(name),
                    e(&content),
                    e(format!("{name}{BACKUP_SUFFIX}"))
                ),
                "plain",
            ),
            Err(_) => card(
                "Edit configuration",
                r#"<p class="error">Could not create a secure confirmation token. Configuration editing is unavailable.</p>"#,
                "fail",
            ),
        }
    };

    let mode = if workbench.allow_edit {
        "Guarded editing enabled (--allow-edit)."
    } else {
        "Read-only (editing needs --allow-edit)."
    };
    let facts = format!(
        r#"
<dl class="facts">
  <div><dt>Project</dt><dd><code>{}</code></dd></div>
  <div><dt>Editable file</dt><dd><code>{}</code></dd></div>
  <div><dt>Mode</dt><dd>{mode}</dd></div>
</dl>"#,
        e(workbench.project_dir.display().to_string()),
        e(name)
    );
    let limits = card(
        "Limits",
        &format!(
            "<ul>\
<li>Loopback only, with no authentication: do not expose this workbench \
to an untrusted network.</li>\
<li>Only {} in the project root can be \
edited; traversal, subdirectories, and symlinks are rejected.</li>\
<li>Requests are bounded at {MAX_EDIT_BYTES} bytes and need a single-use \
confirmation token plus a loopback Host header.</li>\
<li>Content is validated by <code>axvora config check</code>; the \
workbench never re-implements that validation.</li>\
</ul>",
            e(ALLOWED_CONFIG_FILES.join(", "))
        ),
        "plain",
    );
    let body = format!("{facts}{validation}{inspection}{editing}{limits}");
    render_page(
        "Configuration",
        &body,
        Some("Inspect axvora.toml, and edit it through the CLI's own validation."),
    )
}
