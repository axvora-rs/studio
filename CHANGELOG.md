# Changelog

All notable changes to this project are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Release target

- `0.2.1` - Stabilization & Hardening (supersedes the unpublished `0.0.2`).

### Added

- Optional studio dev server (`c6e6202`)
- Rust `axvora-studio` workbench (Axum + Tokio) preserving the HTTP API,
  guarded `axvora.toml` editing, and self-test surface of the former Python
  server.

### Changed

- Version policy: `0.0.1 -> 0.0.2 -> 0.2.1` is authoritative; the crates.io `0.1.0`/`0.2.0` artifacts are premature and preserved, never yanked.
- Replaced `server.py` / `tests/test_server.py` with the Rust binary and
  `tests/server_tests.rs`.

## [0.0.1] - 2026-12-19

### Added

- Initial `0.0.1` release.
- Initial commit (`6b60210`).

[Unreleased]: https://github.com/axvora-rs/studio/compare/v0.0.1...HEAD
[0.0.1]: https://github.com/axvora-rs/studio/releases/tag/v0.0.1
