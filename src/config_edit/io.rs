//! Staging, atomic write, and bounded reads for configuration edits.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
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
        create_backup_atomically(target, &bak)?;
        backup = Some(bak);
    }
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let prefix = format!(
        ".{}{}",
        target.file_name().and_then(|s| s.to_str()).unwrap_or("cfg"),
        ".studio-"
    );
    let temp_path = create_temp_file(parent, &prefix, ".tmp", data)?;
    if target.exists() {
        let result = target
            .metadata()
            .and_then(|meta| fs::set_permissions(&temp_path, meta.permissions()));
        if let Err(error) = result {
            let _ = fs::remove_file(&temp_path);
            return Err(error);
        }
    }
    match fs::rename(&temp_path, target) {
        Ok(()) => Ok(backup),
        Err(err) => {
            let _ = fs::remove_file(&temp_path);
            Err(err)
        }
    }
}

fn create_backup_atomically(target: &Path, backup: &Path) -> io::Result<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let name = backup
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("axvora.toml.bak");
    let temp_path = create_temp_file(parent, &format!(".{name}.studio-"), ".tmp", b"")?;
    let result = (|| {
        fs::copy(target, &temp_path)?;
        let permissions = target.metadata()?.permissions();
        fs::set_permissions(&temp_path, permissions)?;
        fs::File::open(&temp_path)?.sync_all()?;
        fs::rename(&temp_path, backup)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp_path);
    }
    result
}

fn create_temp_file(dir: &Path, prefix: &str, suffix: &str, data: &[u8]) -> io::Result<PathBuf> {
    create_temp_file_with(dir, prefix, suffix, data, |bytes| {
        getrandom::fill(bytes).map_err(|error| io::Error::other(error.to_string()))
    })
}

fn create_temp_file_with(
    dir: &Path,
    prefix: &str,
    suffix: &str,
    data: &[u8],
    mut fill_random: impl FnMut(&mut [u8]) -> io::Result<()>,
) -> io::Result<PathBuf> {
    for _ in 0..32 {
        let mut bytes = [0u8; 8];
        fill_random(&mut bytes)?;
        let name = format!("{prefix}{:016x}{suffix}", u64::from_le_bytes(bytes));
        let path = dir.join(&name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                let result = file
                    .write_all(data)
                    .and_then(|()| file.flush())
                    .and_then(|()| file.sync_all());
                drop(file);
                if let Err(error) = result {
                    let _ = fs::remove_file(&path);
                    return Err(error);
                }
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
    let result = (|| {
        let file = fs::File::open(path)?;
        let mut data = Vec::new();
        file.take((limit as u64).saturating_add(1))
            .read_to_end(&mut data)?;
        Ok::<_, io::Error>(data)
    })();
    match result {
        Ok(data) => {
            let truncated = data.len() > limit;
            let slice = &data[..data.len().min(limit)];
            (String::from_utf8_lossy(slice).into_owned(), truncated, None)
        }
        Err(err) => (String::new(), false, Some(err.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use super::{create_temp_file_with, read_text_bounded, write_config_atomically};

    fn temp_dir() -> PathBuf {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).unwrap_or_else(|error| panic!("random fixture name: {error}"));
        let path = std::env::temp_dir().join(format!(
            "axvora-studio-io-{:016x}",
            u64::from_le_bytes(bytes)
        ));
        fs::create_dir(&path).unwrap_or_else(|error| panic!("create fixture dir: {error}"));
        path
    }

    #[test]
    fn temp_entropy_failure_creates_no_file() {
        let dir = temp_dir();
        let result = create_temp_file_with(&dir, ".config-", ".tmp", b"data", |_| {
            Err(std::io::Error::other("entropy unavailable"))
        });
        assert!(result.is_err());
        assert_eq!(
            fs::read_dir(&dir)
                .map(|items| items.count())
                .unwrap_or_default(),
            0
        );
        let _ = fs::remove_dir(dir);
    }

    #[test]
    fn bounded_read_never_returns_more_than_the_limit() {
        let dir = temp_dir();
        let path = dir.join("large.toml");
        fs::write(&path, "x".repeat(1_000_000))
            .unwrap_or_else(|error| panic!("write large fixture: {error}"));
        let (text, truncated, error) = read_text_bounded(&path, 32);
        assert!(error.is_none());
        assert!(truncated);
        assert_eq!(text, "x".repeat(32));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn backup_failure_preserves_the_original_configuration() {
        let dir = temp_dir();
        let target = dir.join("axvora.toml");
        let backup = dir.join("axvora.toml.bak");
        fs::write(&target, "original")
            .unwrap_or_else(|error| panic!("write original config: {error}"));
        fs::create_dir(&backup).unwrap_or_else(|error| panic!("create backup blocker: {error}"));

        assert!(write_config_atomically(&target, "replacement").is_err());
        assert_eq!(
            fs::read_to_string(&target)
                .unwrap_or_else(|error| panic!("read original config: {error}")),
            "original"
        );
        assert_eq!(
            fs::read_dir(&dir)
                .map(|items| items.count())
                .unwrap_or_default(),
            2,
            "failed backup replacement must remove its staging file"
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn backup_replacement_does_not_follow_a_symlink() {
        use std::os::unix::fs::symlink;

        let dir = temp_dir();
        let target = dir.join("axvora.toml");
        let backup = dir.join("axvora.toml.bak");
        let outside = dir.join("outside.txt");
        fs::write(&target, "original")
            .unwrap_or_else(|error| panic!("write original config: {error}"));
        fs::write(&outside, "outside")
            .unwrap_or_else(|error| panic!("write outside sentinel: {error}"));
        symlink(&outside, &backup).unwrap_or_else(|error| panic!("create backup symlink: {error}"));

        write_config_atomically(&target, "replacement")
            .unwrap_or_else(|error| panic!("write config with symlink backup: {error}"));

        assert_eq!(
            fs::read_to_string(&outside)
                .unwrap_or_else(|error| panic!("read outside sentinel: {error}")),
            "outside"
        );
        assert_eq!(
            fs::read_to_string(&backup)
                .unwrap_or_else(|error| panic!("read replaced backup: {error}")),
            "original"
        );
        assert_eq!(
            fs::read_to_string(&target)
                .unwrap_or_else(|error| panic!("read replacement config: {error}")),
            "replacement"
        );
        let _ = fs::remove_dir_all(dir);
    }
}
