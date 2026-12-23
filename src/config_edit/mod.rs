//! Path-confined, CLI-validated, token-confirmed axvora.toml editing.

mod io;
mod path;

use std::collections::HashMap;

use crate::constants::{FORM, MAX_EDIT_BYTES};
use crate::origin::check_request_origin;
use crate::workbench::Workbench;

pub use io::{read_text_bounded, validate_config_content, write_config_atomically};
pub use path::resolve_config_target;

#[derive(Debug, Clone)]
pub struct EditRejected {
    pub status: u16,
    pub message: String,
}

impl EditRejected {
    pub(crate) fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct EditOutcome {
    pub status: u16,
    pub title: String,
    pub message: String,
    pub diagnostics: String,
    pub wrote: bool,
}

impl EditOutcome {
    fn new(status: u16, title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status,
            title: title.into(),
            message: message.into(),
            diagnostics: String::new(),
            wrote: false,
        }
    }

    fn with_diagnostics(mut self, diagnostics: impl Into<String>) -> Self {
        self.diagnostics = diagnostics.into();
        self
    }

    fn written(mut self) -> Self {
        self.wrote = true;
        self
    }
}

/// Validate and apply one guarded edit; every refusal writes nothing.
pub fn apply_config_edit(
    workbench: &Workbench,
    relative: Option<&str>,
    content: Option<&str>,
    token: Option<&str>,
) -> EditOutcome {
    if !workbench.allow_edit {
        return EditOutcome::new(
            403,
            "Editing disabled",
            "The workbench is read-only by default; restart it with --allow-edit.",
        );
    }
    if !workbench.consume_token(token) {
        return EditOutcome::new(
            403,
            "Confirmation token rejected",
            "The token is missing, expired, or already used. Reload the configuration page.",
        );
    }
    let Some(content) = content else {
        return EditOutcome::new(
            400,
            "Missing content",
            "The form did not include 'content'.",
        );
    };
    let encoded_len = content.len();
    if encoded_len > MAX_EDIT_BYTES {
        return EditOutcome::new(
            413,
            "Edit too large",
            format!("The proposed content is {encoded_len} bytes; the limit is {MAX_EDIT_BYTES}."),
        );
    }
    let target = match resolve_config_target(workbench.project_dir(), relative) {
        Ok(path) => path,
        Err(exc) => return EditOutcome::new(exc.status, "Edit rejected", exc.message),
    };
    let validation = validate_config_content(workbench, &target, content);
    if let Some(error) = validation.error {
        return EditOutcome::new(
            503,
            "Cannot validate",
            format!("{error} The edit was not applied."),
        );
    }
    if validation.returncode != Some(0) {
        let diagnostics = {
            let raw = if !validation.stderr.trim().is_empty() {
                validation.stderr.trim()
            } else {
                validation.stdout.trim()
            };
            if raw.is_empty() {
                format!(
                    "The CLI exited with code {}.",
                    validation.returncode.unwrap_or(-1)
                )
            } else {
                raw.to_owned()
            }
        };
        return EditOutcome::new(
            422,
            "Configuration is invalid",
            "The AXVORA CLI rejected the proposed content; nothing was written.",
        )
        .with_diagnostics(diagnostics);
    }
    match write_config_atomically(&target, content) {
        Ok(backup) => {
            let mut detail = format!(
                "Saved {} ({encoded_len} bytes).",
                target
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("axvora.toml")
            );
            if let Some(backup) = backup {
                detail.push_str(&format!(
                    " The previous version is in {}.",
                    backup
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("axvora.toml.bak")
                ));
            }
            EditOutcome::new(200, "Configuration saved", detail).written()
        }
        Err(exc) => EditOutcome::new(
            500,
            "Write failed",
            format!("The existing file was left untouched: {exc}"),
        ),
    }
}

/// Route and validate a POST independently of the HTTP socket layer.
pub fn process_post(
    workbench: &Workbench,
    path: &str,
    host: Option<&str>,
    origin: Option<&str>,
    content_type: Option<&str>,
    body: &[u8],
) -> EditOutcome {
    if path != "/config" {
        return EditOutcome::new(
            405,
            "Method not allowed",
            "Only GET and HEAD are supported outside the configuration editor.",
        );
    }
    if let Some(origin_error) = check_request_origin(host, origin) {
        return EditOutcome::new(403, "Request origin rejected", origin_error);
    }
    let ct = content_type.unwrap_or("").to_ascii_lowercase();
    if !ct.starts_with(FORM) {
        return EditOutcome::new(
            415,
            "Unsupported content type",
            format!("Submit the form as {FORM}."),
        );
    }
    if body.len() > MAX_EDIT_BYTES {
        return EditOutcome::new(
            413,
            "Edit too large",
            format!("The request body exceeds {MAX_EDIT_BYTES} bytes."),
        );
    }
    let text = match std::str::from_utf8(body) {
        Ok(text) => text,
        Err(err) => {
            return EditOutcome::new(
                400,
                "Malformed form",
                format!("Could not parse the form body: {err}"),
            );
        }
    };
    let mut owned: HashMap<String, Vec<String>> = HashMap::new();
    let mut field_count = 0usize;
    for (key, value) in url::form_urlencoded::parse(text.as_bytes()) {
        field_count += 1;
        if field_count > 10 {
            return EditOutcome::new(
                400,
                "Malformed form",
                "Could not parse the form body: too many fields",
            );
        }
        owned
            .entry(key.into_owned())
            .or_default()
            .push(value.into_owned());
    }
    for name in ["token", "path", "content"] {
        if owned.get(name).map(|v| v.len()).unwrap_or(0) > 1 {
            return EditOutcome::new(
                400,
                "Malformed form",
                "Each form field may appear only once.",
            );
        }
    }
    let path_v = owned
        .get("path")
        .and_then(|v| v.first())
        .map(String::as_str);
    let content_v = owned
        .get("content")
        .and_then(|v| v.first())
        .map(String::as_str);
    let token_v = owned
        .get("token")
        .and_then(|v| v.first())
        .map(String::as_str);
    apply_config_edit(workbench, path_v, content_v, token_v)
}
