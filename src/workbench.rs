//! Workbench state: project path, CLI, runner, and single-use edit tokens.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::cli::{CliResult, CliRunner, default_runner};
use crate::constants::{DEFAULT_TIMEOUT_SECS, MAX_CLI_BYTES, MAX_PENDING_TOKENS, TOKEN_TTL_SECS};

#[derive(Clone)]
pub struct Workbench {
    pub project_dir: PathBuf,
    pub cli: Option<PathBuf>,
    pub timeout: u64,
    pub max_bytes: usize,
    pub runner: CliRunner,
    pub allow_edit: bool,
    tokens: Arc<Mutex<HashMap<String, Instant>>>,
}

impl Workbench {
    pub fn new(project_dir: PathBuf, cli: Option<PathBuf>) -> Self {
        Self {
            project_dir,
            cli,
            timeout: DEFAULT_TIMEOUT_SECS,
            max_bytes: MAX_CLI_BYTES,
            runner: default_runner(),
            allow_edit: false,
            tokens: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn with_runner(mut self, runner: CliRunner) -> Self {
        self.runner = runner;
        self
    }

    pub fn with_allow_edit(mut self, allow: bool) -> Self {
        self.allow_edit = allow;
        self
    }

    pub fn with_timeout(mut self, timeout: u64) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn run(&self, args: &[&str]) -> CliResult {
        (self.runner)(
            self.cli.as_deref(),
            args,
            &self.project_dir,
            self.timeout,
            self.max_bytes,
        )
    }

    /// Mint a single-use confirmation token for one edit form.
    pub fn issue_token(&self) -> std::io::Result<String> {
        let token = random_token()?;
        let expiry = Instant::now() + Duration::from_secs(TOKEN_TTL_SECS);
        let mut guard = self
            .tokens
            .lock()
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        let now = Instant::now();
        guard.retain(|_, exp| *exp > now);
        while guard.len() >= MAX_PENDING_TOKENS {
            if let Some(key) = guard.keys().next().cloned() {
                guard.remove(&key);
            } else {
                break;
            }
        }
        guard.insert(token.clone(), expiry);
        Ok(token)
    }

    /// Validate and burn a token; a token never authorises a second edit.
    pub fn consume_token(&self, token: Option<&str>) -> bool {
        let Some(token) = token.filter(|t| !t.is_empty()) else {
            return false;
        };
        let Ok(mut guard) = self.tokens.lock() else {
            return false;
        };
        match guard.remove(token) {
            Some(expiry) => expiry > Instant::now(),
            None => false,
        }
    }

    pub fn project_dir(&self) -> &Path {
        &self.project_dir
    }
}

fn random_token() -> std::io::Result<String> {
    random_token_with(|bytes| getrandom::fill(bytes).map_err(|error| error.to_string()))
}

fn random_token_with(
    fill: impl FnOnce(&mut [u8]) -> Result<(), String>,
) -> std::io::Result<String> {
    let mut bytes = [0u8; 32];
    fill(&mut bytes).map_err(std::io::Error::other)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_generation_fails_closed_when_entropy_fails() {
        let token = random_token_with(|_| Err("entropy unavailable".to_owned()));
        assert!(token.is_err());
    }
}
