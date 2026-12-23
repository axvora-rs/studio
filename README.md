# AXVORA Studio

AXVORA Studio is the optional graphical developer experience for composing and
operating AXVORA projects. This repository currently contains a minimal local
workbench; it is not a full IDE.

## Local workbench

`axvora-studio` is a Rust (Axum + Tokio) web view of an AXVORA project,
read-only by default. It renders the existing CLI's own output where it can:
`axvora doctor --json`, `axvora new --help`, and `axvora --help`. It never
duplicates framework validation or service lifecycle logic. With `--allow-edit`
it can also edit `axvora.toml`, but only after the real `axvora config check`
accepts the proposed content.

```sh
# build once
cargo build --release

# from an AXVORA project directory (or pass --project)
cargo run -- --port 8765
# or
./target/release/axvora-studio --port 8765

# explicit CLI and project
cargo run -- --project ../my-app --bin ../axvora/target/debug/axvora

# opt in to guarded configuration editing
cargo run -- --project ../my-app --allow-edit
```

Options: `--bind` (default `127.0.0.1`), `--port` (default `8765`, `0` picks a
free port), `--project`, `--bin`, `--timeout`, `--allow-edit`, and
`--self-test`.

Pages:

| Route | What it shows |
| --- | --- |
| `/` | Project path, CLI path, doctor summary, next steps |
| `/doctor` | Readiness checks, full doctor JSON, and the JSON contract |
| `/config` | Current `axvora.toml`, its CLI validation, and (with `--allow-edit`) the guarded edit form |
| `/new` | Live `axvora new --help` output and the documented invocation |
| `/commands` | Live top-level help, command reference, doctor contract |
| `/api/doctor` | The raw doctor report as JSON (`503` without a CLI, `502` on bad JSON) |
| `/healthz` | Small JSON liveness response |

What is graphical: the HTML pages and their styling in a local browser. What
can be inspected: doctor readiness, the service startup order, CLI help, the
JSON contract, and the current `axvora.toml` with its validation result. What
can be edited: only `axvora.toml` in the project root, and only when the server
was started with `--allow-edit`. What is optional: the workbench is a client of
the CLI; projects build and run without it.

Guarded editing:

- The path must be exactly `axvora.toml` in the project root. Absolute paths,
  traversal, subdirectories, and symlinks are rejected, and the canonical path
  must stay inside the project.
- Proposed content is written to a temporary file in the project and checked by
  `axvora config check --file ...`; the real CLI's diagnostics are shown and
  nothing is written when it reports an error.
- The form carries a single-use confirmation token minted per page view, and
  the request must have a loopback `Host` header (and a matching `Origin` when
  one is sent). Request bodies are capped at 64 KiB.
- A successful edit copies the old file to `axvora.toml.bak` and replaces the
  target atomically (same-directory temp file + rename), so a failure leaves the
  original untouched.

Limits and safety:

- Binds to loopback by default. There is no authentication, so do not expose it
  to an untrusted network (`--bind` elsewhere prints a warning). Editing is
  intended for a single developer on the local machine.
- The CLI runs without a shell, with a 10 second default timeout and output
  clipped at 64 KiB per stream.
- No external assets, fonts, JavaScript framework, npm, telemetry, or secrets.
- Dynamic CLI output and file contents are HTML-escaped before rendering; the
  request body is not logged.
- Editing is off by default; without `--allow-edit` the workbench is read-only
  and POST requests to `/config` are refused.

Tests:

```sh
cargo test
cargo run -- --self-test
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
```


## Boundary

- Studio may inspect and edit project-level AXVORA configuration through
  documented, versioned interfaces.
- Framework behavior and service lifecycle remain in the Rust libraries and
  CLI; Studio must not fork their business logic.
- Studio is an optional client. Projects remain buildable and operable without
  it, and its installation must not become a framework dependency.
- Local-first workflows are the default. Network services and hosted accounts
  require an explicit product decision.

## Readiness criteria

Before adding a UI, define the supported project-manifest contract, CLI/API
integration surface, persistence model, platform targets, and accessibility
requirements. Keep the first implementation focused on a concrete developer
workflow and validate that workflow against the CLI.

## Support & community

- Questions and ideas: [GitHub Discussions on axvora](https://github.com/axvora-rs/axvora/discussions)
- Bugs and docs fixes: reporting guidance in the [axvora repository](https://github.com/axvora-rs/axvora/blob/master/CONTRIBUTING.md#reporting-bugs); please check the repository-local `AGENTS.md` and the [contribution guide](https://github.com/axvora-rs/axvora/blob/master/CONTRIBUTING.md) first.
- Security issues: follow the [security policy](https://github.com/axvora-rs/axvora/blob/master/SECURITY.md); do not open a public issue with exploit details.

## License

Apache-2.0. See [LICENSE](LICENSE).
