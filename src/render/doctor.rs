//! Doctor summary and page rendering.

use serde_json::Value;

use crate::constants::DOCTOR_CONTRACT;
use crate::doctor::{DoctorView, load_doctor};
use crate::escape::{e, pre};
use crate::render::pages::{card, render_page};
use crate::workbench::Workbench;

pub fn render_check_list(checks: &[Value]) -> String {
    let mut items = Vec::new();
    for check in checks {
        let Some(obj) = check.as_object() else {
            continue;
        };
        let passed = obj.get("status").and_then(|v| v.as_str()) == Some("passed");
        let name = obj
            .get("name")
            .map(value_as_display)
            .unwrap_or_else(|| "check".to_owned());
        let message = obj.get("message").map(value_as_display).unwrap_or_default();
        let hint = obj
            .get("remediation")
            .map(|v| {
                format!(
                    r#"<br><span class="hint">{}</span>"#,
                    e(value_as_display(v))
                )
            })
            .unwrap_or_default();
        let cls = if passed { "pass" } else { "fail" };
        items.push(format!(
            r#"<li class="{cls}"><strong>{}</strong>: {}{hint}</li>"#,
            e(name),
            e(message)
        ));
    }
    if items.is_empty() {
        return r#"<p class="muted">No checks were reported.</p>"#.to_owned();
    }
    format!(r#"<ul class="checks">{}</ul>"#, items.join(""))
}

fn value_as_display(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

pub fn render_doctor_summary(view: &DoctorView) -> String {
    if let Some(error) = &view.result.error {
        return card(
            "Readiness",
            &format!(
                r#"<p class="error">{}</p><p class="muted">The documented JSON contract is on the CLI reference page.</p>"#,
                e(error)
            ),
            "fail",
        );
    }
    let Some(report) = &view.report else {
        let raw = if !view.result.stdout.is_empty() {
            view.result.stdout.as_str()
        } else {
            view.result.stderr.as_str()
        };
        return card(
            "Readiness",
            &format!(
                r#"<p class="error">{}</p>{}"#,
                e(view.parse_error.as_deref().unwrap_or("No doctor report.")),
                pre(raw)
            ),
            "fail",
        );
    };
    let ok = report.get("ok") == Some(&Value::Bool(true));
    let badge = if ok {
        r#"<span class="badge pass">ready</span>"#
    } else {
        r#"<span class="badge fail">issues found</span>"#
    };
    let checks = report
        .get("checks")
        .and_then(|v| v.as_array())
        .map(|a| a.as_slice())
        .unwrap_or(&[]);
    let mut details = Vec::new();
    if let Some(application) = report.get("application").and_then(|v| v.as_object()) {
        details.push(format!(
            "<p>Application <strong>{}</strong> ({}): {} services, {} databases, {} remote services.</p>",
            e(application
                .get("name")
                .map(value_as_display)
                .unwrap_or_else(|| "unnamed".into())),
            e(application
                .get("environment")
                .map(value_as_display)
                .unwrap_or_else(|| "unknown environment".into())),
            e(application
                .get("services")
                .map(value_as_display)
                .unwrap_or_else(|| "0".into())),
            e(application
                .get("databases")
                .map(value_as_display)
                .unwrap_or_else(|| "0".into())),
            e(application
                .get("remote_services")
                .map(value_as_display)
                .unwrap_or_else(|| "0".into())),
        ));
    }
    if let Some(services) = report.get("services").and_then(|v| v.as_object()) {
        let order_text = match services.get("startup_order").and_then(|v| v.as_array()) {
            Some(order) if !order.is_empty() => order
                .iter()
                .map(|item| e(value_as_display(item)))
                .collect::<Vec<_>>()
                .join(", "),
            _ => "none".to_owned(),
        };
        details.push(format!(
            "<p>Services: {}. Startup order: {order_text}.</p>",
            e(services
                .get("count")
                .map(value_as_display)
                .unwrap_or_else(|| "0".into()))
        ));
    }
    let exit_note = match view.result.returncode {
        Some(code) if code != 0 => format!(
            r#"<p class="muted">The CLI exited with code {}; a non-zero doctor exit means issues were found.</p>"#,
            e(code.to_string())
        ),
        _ => String::new(),
    };
    let body = format!(
        "<p>{badge}</p>{}{}{exit_note}",
        render_check_list(checks),
        details.join("")
    );
    card("Readiness", &body, if ok { "pass" } else { "fail" })
}

pub fn render_doctor_json(view: &DoctorView) -> String {
    match &view.report {
        None => pre(if !view.result.stdout.is_empty() {
            view.result.stdout.as_str()
        } else if !view.result.stderr.is_empty() {
            view.result.stderr.as_str()
        } else {
            view.result.error.as_deref().unwrap_or("")
        }),
        Some(report) => {
            let pretty =
                serde_json::to_string_pretty(report).unwrap_or_else(|_| report.to_string());
            pre(&pretty)
        }
    }
}

pub fn render_doctor_page(workbench: &Workbench) -> String {
    let view = load_doctor(workbench);
    let command = view.result.command.join(" ");
    let mut details = format!(
        r#"<p class="muted">Command: <code>{}</code> in <code>{}</code>"#,
        e(&command),
        e(workbench.project_dir.display().to_string())
    );
    if let Some(code) = view.result.returncode {
        details.push_str(&format!(" · exit code {}", e(code.to_string())));
    }
    if view.result.truncated {
        details.push_str(&format!(
            " · output truncated at {} bytes",
            e(workbench.max_bytes.to_string())
        ));
    }
    details.push_str("</p>");
    let body = format!(
        "{}{}{}{}",
        details,
        render_doctor_summary(&view),
        card("Full doctor JSON", &render_doctor_json(&view), "plain"),
        card("JSON contract", &pre(DOCTOR_CONTRACT), "plain")
    );
    render_page(
        "Doctor",
        &body,
        Some("Readiness checks from axvora doctor --json."),
    )
}
