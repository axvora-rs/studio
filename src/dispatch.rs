//! Pure GET path routing used by HTTP handlers and unit tests.

use serde_json::{Value, json};

use crate::constants::{HTML, JSON};
use crate::doctor::load_doctor;
use crate::render::{
    render_commands_page, render_config_page, render_dashboard, render_doctor_page,
    render_new_page, render_not_found,
};
use crate::workbench::Workbench;

#[derive(Debug, Clone)]
pub struct DispatchResponse {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

fn encode(text: &str) -> Vec<u8> {
    text.as_bytes().to_vec()
}

/// Route a GET path to (status, content type, body).
pub fn dispatch(workbench: &Workbench, path: &str) -> DispatchResponse {
    match path {
        "/" => DispatchResponse {
            status: 200,
            content_type: HTML,
            body: encode(&render_dashboard(workbench)),
        },
        "/doctor" => DispatchResponse {
            status: 200,
            content_type: HTML,
            body: encode(&render_doctor_page(workbench)),
        },
        "/config" => DispatchResponse {
            status: 200,
            content_type: HTML,
            body: encode(&render_config_page(workbench)),
        },
        "/new" => DispatchResponse {
            status: 200,
            content_type: HTML,
            body: encode(&render_new_page(workbench)),
        },
        "/commands" => DispatchResponse {
            status: 200,
            content_type: HTML,
            body: encode(&render_commands_page(workbench)),
        },
        "/api/doctor" => {
            let view = load_doctor(workbench);
            if let Some(error) = &view.result.error {
                return DispatchResponse {
                    status: 503,
                    content_type: JSON,
                    body: encode(&json!({"ok": false, "error": error}).to_string()),
                };
            }
            match view.report {
                None => DispatchResponse {
                    status: 502,
                    content_type: JSON,
                    body: encode(
                        &json!({
                            "ok": false,
                            "error": view.parse_error.unwrap_or_else(|| "No report.".into())
                        })
                        .to_string(),
                    ),
                },
                Some(report) => DispatchResponse {
                    status: 200,
                    content_type: JSON,
                    body: encode(&sorted_json(&report)),
                },
            }
        }
        "/healthz" => DispatchResponse {
            status: 200,
            content_type: JSON,
            body: encode(&json!({"ok": true, "service": "axvora-studio-workbench"}).to_string()),
        },
        other => DispatchResponse {
            status: 404,
            content_type: HTML,
            body: encode(&render_not_found(other)),
        },
    }
}

fn sorted_json(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<_> = map.keys().collect();
            keys.sort();
            let mut out = String::from("{");
            for (i, key) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap_or_default());
                out.push(':');
                out.push_str(&sorted_json(&map[*key]));
            }
            out.push('}');
            out
        }
        Value::Array(items) => {
            let parts: Vec<_> = items.iter().map(sorted_json).collect();
            format!("[{}]", parts.join(","))
        }
        other => serde_json::to_string(other).unwrap_or_else(|_| "null".into()),
    }
}
