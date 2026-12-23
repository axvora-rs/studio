//! Load and parse `axvora doctor --json`.

use serde_json::Value;

use crate::cli::CliResult;
use crate::workbench::Workbench;

#[derive(Debug, Clone)]
pub struct DoctorView {
    pub result: CliResult,
    pub report: Option<Value>,
    pub parse_error: Option<String>,
}

pub fn load_doctor(workbench: &Workbench) -> DoctorView {
    let result = workbench.run(&["doctor", "--json"]);
    if result.error.is_some() {
        return DoctorView {
            result,
            report: None,
            parse_error: None,
        };
    }
    let text = result.stdout.trim();
    if text.is_empty() {
        return DoctorView {
            result,
            report: None,
            parse_error: Some("The CLI returned no JSON output.".to_owned()),
        };
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => DoctorView {
            result,
            report: Some(Value::Object(map)),
            parse_error: None,
        },
        Ok(_) => DoctorView {
            result,
            report: None,
            parse_error: Some("Doctor JSON was not an object.".to_owned()),
        },
        Err(err) => DoctorView {
            result,
            report: None,
            parse_error: Some(format!(
                "Could not parse doctor JSON: {} (line {}).",
                err.to_string()
                    .split(" at ")
                    .next()
                    .unwrap_or("invalid JSON"),
                err.line()
            )),
        },
    }
}
