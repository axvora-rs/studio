# Changelog

All notable changes to this project are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.2.3] - 2026-12-26

Engineering quality & release checkpoint. Patch-line candidate on top of `0.2.2` (not published to crates.io).

### Fixed

- Configuration writes are atomic (backup via temp file + rename) and
  permission-preservation failures are now propagated instead of ignored.

### Changed

- Coordinated workspace version bump to `0.2.3`.
- Removed unused `serde` dependency.

## [0.2.2] - 2026-12-24

Foundation Consolidation & Developer Adoption. Documentation / studio workspace version alignment.

### Changed

- Coordinated workspace version bump to `0.2.2`.

## [0.0.1] - 2026-12-19

### Added

- Initial `0.0.1` release.
- Initial commit (`6b60210`).

[Unreleased]: https://github.com/axvora-rs/studio/compare/v0.2.2...HEAD
[0.2.2]: https://github.com/axvora-rs/studio/releases/tag/v0.2.2
[0.0.1]: https://github.com/axvora-rs/studio/releases/tag/v0.0.1
