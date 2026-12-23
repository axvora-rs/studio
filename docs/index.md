# AXVORA Studio Documentation

Discovery entry point for the `studio` repository.

- **Profile:** Minimal (per the AXVORA documentation architecture standard). Studio has no GUI and no framework dependencies yet, so only this index is maintained.
- **Deviations:** None recorded (DA-G4).

## What exists today

AXVORA Studio is the optional graphical developer experience for composing and
operating AXVORA projects. The repository currently contains a minimal,
dependency-free local workbench, not a full IDE: there is no GUI application
yet. A future UI is gated on the readiness criteria in the
[README](../README.md#readiness-criteria) (project-manifest contract, CLI/API
surface, persistence model, platform targets, accessibility).

The workbench is `server.py`, a local web view of an AXVORA project served over
loopback. It is read-only by default: it renders the AXVORA CLI's own output
(`axvora doctor --json`, `axvora new --help`, `axvora --help`) rather than
reimplementing framework logic. With `--allow-edit` it can edit `axvora.toml` in
the project root, but only after the real `axvora config check` accepts the
proposed content. It uses only the Python standard library.

## Entry points

| Need | Where |
|---|---|
| Overview, workbench usage, routes, limits, boundary | [README](../README.md) |
| Repository instructions (optional client, no duplicated framework logic, no GUI yet) | [AGENTS](../AGENTS.md) |
| Security policy and vulnerability reporting | [SECURITY](../SECURITY.md) |
| Server entry point (routes, guarded editing, self-test) | [server.py](../server.py) |
| Tests | [tests/test_server.py](../tests/test_server.py) |
| License | [LICENSE](../LICENSE) |

## How to verify

Standard library only; run from this repository:

```sh
python3 -m unittest discover -s tests -t . -v
python3 server.py --self-test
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

- [Version policy](version-policy.md) - declared release line and pinning guidance; ecosystem version sources are under reconciliation.
