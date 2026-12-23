//! CLI discovery and bounded subprocess execution (no shell).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::constants::{DEFAULT_TIMEOUT_SECS, MAX_CLI_BYTES};

#[derive(Debug, Clone)]
pub struct CliResult {
    pub command: Vec<String>,
    pub returncode: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub error: Option<String>,
    pub truncated: bool,
}

impl CliResult {
    pub fn ran(&self) -> bool {
        self.error.is_none() && self.returncode.is_some()
    }
}

/// Injectable CLI runner used by the workbench (and tests).
pub type CliRunner =
    Arc<dyn Fn(Option<&Path>, &[&str], &Path, u64, usize) -> CliResult + Send + Sync>;

pub fn default_runner() -> CliRunner {
    Arc::new(run_cli)
}

fn clip(data: &[u8], limit: usize) -> (Vec<u8>, bool) {
    if data.len() <= limit {
        (data.to_vec(), false)
    } else {
        (data[..limit].to_vec(), true)
    }
}

fn decode_lossy(data: &[u8]) -> String {
    String::from_utf8_lossy(data).into_owned()
}

fn command_label(binary: Option<&Path>, args: &[&str]) -> Vec<String> {
    let mut cmd = Vec::with_capacity(1 + args.len());
    cmd.push(
        binary
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "axvora".to_owned()),
    );
    cmd.extend(args.iter().map(|s| (*s).to_owned()));
    cmd
}

/// Run the CLI without a shell, with a timeout and bounded output size.
pub fn run_cli(
    binary: Option<&Path>,
    args: &[&str],
    cwd: &Path,
    timeout_secs: u64,
    max_bytes: usize,
) -> CliResult {
    let command = command_label(binary, args);
    let Some(binary) = binary else {
        return CliResult {
            command,
            returncode: None,
            stdout: String::new(),
            stderr: String::new(),
            error: Some(
                "AXVORA CLI not found. Pass --bin, set AXVORA_BIN, or put axvora on PATH."
                    .to_owned(),
            ),
            truncated: false,
        };
    };

    let mut child = match Command::new(binary)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return CliResult {
                command,
                returncode: None,
                stdout: String::new(),
                stderr: String::new(),
                error: Some(format!("Executable not found: {}", binary.display())),
                truncated: false,
            };
        }
        Err(err) => {
            return CliResult {
                command,
                returncode: None,
                stdout: String::new(),
                stderr: String::new(),
                error: Some(format!("Could not run the AXVORA CLI: {err}")),
                truncated: false,
            };
        }
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_handle = thread::spawn(move || read_pipe(stdout));
    let err_handle = thread::spawn(move || read_pipe(stderr));

    let timeout = Duration::from_secs(timeout_secs);
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = out_handle.join();
                let _ = err_handle.join();
                return CliResult {
                    command,
                    returncode: None,
                    stdout: String::new(),
                    stderr: String::new(),
                    error: Some(format!("Command timed out after {timeout_secs}s.")),
                    truncated: false,
                };
            }
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(err) => {
                let _ = child.kill();
                let _ = out_handle.join();
                let _ = err_handle.join();
                return CliResult {
                    command,
                    returncode: None,
                    stdout: String::new(),
                    stderr: String::new(),
                    error: Some(format!("Could not run the AXVORA CLI: {err}")),
                    truncated: false,
                };
            }
        }
    };

    let stdout_bytes = out_handle.join().unwrap_or_default();
    let stderr_bytes = err_handle.join().unwrap_or_default();
    let (stdout_clipped, out_trunc) = clip(&stdout_bytes, max_bytes);
    let (stderr_clipped, err_trunc) = clip(&stderr_bytes, max_bytes);

    CliResult {
        command,
        returncode: status.code().or(Some(if status.success() { 0 } else { 1 })),
        stdout: decode_lossy(&stdout_clipped),
        stderr: decode_lossy(&stderr_clipped),
        error: None,
        truncated: out_trunc || err_trunc,
    }
}

fn read_pipe(pipe: Option<impl Read>) -> Vec<u8> {
    let mut buf = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_end(&mut buf);
    }
    buf
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Resolve the AXVORA binary: --bin, AXVORA_BIN, PATH, then sibling checkouts.
pub fn find_cli(explicit: Option<&str>, project_dir: &Path) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(explicit) = explicit {
        candidates.push(expand_user(explicit));
    }
    if let Ok(from_env) = std::env::var("AXVORA_BIN")
        && !from_env.is_empty()
    {
        candidates.push(expand_user(&from_env));
    }
    if let Some(on_path) = which("axvora") {
        candidates.push(on_path);
    }

    let studio_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut roots = vec![project_dir.to_path_buf(), studio_root];
    for root in roots.drain(..) {
        let Ok(resolved) = root.canonicalize() else {
            continue;
        };
        let mut bases = vec![resolved.clone()];
        let mut parent = resolved.parent();
        for _ in 0..3 {
            if let Some(p) = parent {
                bases.push(p.to_path_buf());
                parent = p.parent();
            }
        }
        for base in bases {
            for profile in ["debug", "release"] {
                candidates.push(
                    base.join("axvora")
                        .join("target")
                        .join(profile)
                        .join("axvora"),
                );
                candidates.push(base.join("target").join(profile).join("axvora"));
            }
        }
    }

    for candidate in candidates {
        if is_executable(&candidate)
            && let Ok(resolved) = candidate.canonicalize()
        {
            return Some(resolved);
        }
    }
    None
}

fn expand_user(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(path)
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Convenience wrapper matching the Python default timeout/bytes.
pub fn run_cli_defaults(binary: Option<&Path>, args: &[&str], cwd: &Path) -> CliResult {
    run_cli(binary, args, cwd, DEFAULT_TIMEOUT_SECS, MAX_CLI_BYTES)
}
