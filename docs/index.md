# AXVORA Studio Documentation

Discovery entry point for the `studio` repository.

- **Profile:** Minimal (per the AXVORA documentation architecture standard). Studio has no GUI and no framework dependencies yet, so only this index is maintained.
- **Deviations:** None recorded (DA-G4).

## What exists today

AXVORA Studio is the optional graphical developer experience for composing and
operating AXVORA projects. The repository currently contains a minimal local
workbench, not a full IDE: there is no GUI application yet. A future UI is
gated on the readiness criteria in the
[README](../README.md#readiness-criteria) (project-manifest contract, CLI/API
surface, persistence model, platform targets, accessibility).

The workbench is the `axvora-studio` binary (Axum + Tokio), a local web view of
an AXVORA project served over loopback. It is read-only by default: it renders
the AXVORA CLI's own output (`axvora doctor --json`, `axvora new --help`,
`axvora --help`) rather than reimplementing framework logic. With `--allow-edit`
it can edit `axvora.toml` in the project root, but only after the real
`axvora config check` accepts the proposed content.

## Entry points

| Need | Where |
|---|---|
| Overview, workbench usage, routes, limits, boundary | [README](../README.md) |
| Repository instructions (optional client, no duplicated framework logic, no GUI yet) | [AGENTS](../AGENTS.md) |
| Security policy and vulnerability reporting | [SECURITY](../SECURITY.md) |
| Server library and HTTP routes | [src/lib.rs](../src/lib.rs) |
| Binary entry (`--self-test`, bind/CLI flags) | [src/main.rs](../src/main.rs) |
| Tests | [tests/server_tests.rs](../tests/server_tests.rs) |
| License | [LICENSE](../LICENSE) |

## How to verify

From this repository:

```sh
cargo test
cargo run -- --self-test
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
```

Do not expose the workbench to an untrusted network: it binds to loopback by
default and has no authentication. The workbench's safety limits (loopback-only
binding, path-confined edits, single-use tokens, bounded request bodies,
atomic writes with a `.bak` backup) are described in the
[README](../README.md) and exercised by the tests.

## Documentation scope

Only this index exists. Architecture, reference, security, and
implementation-status sections will be added when Studio has capabilities that
need them; they are intentionally not scaffolded ahead of time (DA-S1). The
Rust framework and CLI behavior Studio consumes is documented in the owning
repositories, not here.

## Release

- [Version policy](version-policy.md) - authoritative release line (`0.2.1`, maintainer decision 2026-12-23) and pinning guidance.
