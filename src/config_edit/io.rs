//! Staging, atomic write, and bounded reads for configuration edits.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::cli::CliResult;
use crate::constants::BACKUP_SUFFIX;
use crate::workbench::Workbench;

/// Validate proposed content with the real CLI, never a Rust copy of it.
pub fn validate_config_content(workbench: &Workbench, target: &Path, content: &str) -> CliResult {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let prefix = format!(
        ".{}{}",
        target.file_name().and_then(|s| s.to_str()).unwrap_or("cfg"),
        ".studio-"
    );
    let temp_path = match create_temp_file(parent, &prefix, ".tmp", content.as_bytes()) {
        Ok(path) => path,
        Err(err) => {
            return CliResult {
                command: vec!["axvora".into(), "config".into(), "check".into()],
                returncode: None,
                stdout: String::new(),
                stderr: String::new(),
                error: Some(format!("Could not stage proposed content: {err}")),
                truncated: false,
            };
        }
    };
    let result = workbench.run(&[
        "config",
        "check",
        "--file",
        temp_path.to_str().unwrap_or(""),
    ]);
    let _ = fs::remove_file(&temp_path);
    let temp_s = temp_path.to_string_lossy();
    let target_s = target.to_string_lossy();
    CliResult {
        command: result.command,
        returncode: result.returncode,
        stdout: result.stdout.replace(temp_s.as_ref(), target_s.as_ref()),
        stderr: result.stderr.replace(temp_s.as_ref(), target_s.as_ref()),
        error: result.error,
        truncated: result.truncated,
    }
}

/// Write via same-directory temp + rename, keeping a .bak of the old file.
pub fn write_config_atomically(target: &Path, content: &str) -> io::Result<Option<PathBuf>> {
    let data = content.as_bytes();
    let mut backup = None;
    if target.exists() {
        let bak = target.with_file_name(format!(
            "{}{}",
            target
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("axvora.toml"),
            BACKUP_SUFFIX
        ));
        fs::copy(target, &bak)?;
        backup = Some(bak);
    }
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let prefix = format!(
        ".{}{}",
        target.file_name().and_then(|s| s.to_str()).unwrap_or("cfg"),
        ".studio-"
    );
    let temp_path = create_temp_file(parent, &prefix, ".tmp", data)?;
    if target.exists()
        && let Ok(meta) = target.metadata()
    {
        let _ = fs::set_permissions(&temp_path, meta.permissions());
    }
    match fs::rename(&temp_path, target) {
        Ok(()) => Ok(backup),
        Err(err) => {
            let _ = fs::remove_file(&temp_path);
            Err(err)
        }
    }
}

fn create_temp_file(dir: &Path, prefix: &str, suffix: &str, data: &[u8]) -> io::Result<PathBuf> {
    for _ in 0..32 {
        let mut bytes = [0u8; 8];
        let _ = getrandom::fill(&mut bytes);
        let name = format!("{prefix}{:016x}{suffix}", u64::from_le_bytes(bytes));
        let path = dir.join(&name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(data)?;
                file.flush()?;
                let _ = file.sync_all();
                return Ok(path);
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not create a unique temporary file",
    ))
}

/// Bounded read of a UTF-8 (lossy) text file.
pub fn read_text_bounded(path: &Path, limit: usize) -> (String, bool, Option<String>) {
    match fs::read(path) {
        Ok(data) => {
            let truncated = data.len() > limit;
            let slice = if truncated { &data[..limit] } else { &data[..] };
            (String::from_utf8_lossy(slice).into_owned(), truncated, None)
        }
        Err(err) => (String::new(), false, Some(err.to_string())),
    }
}
