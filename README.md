# AXVORA Studio

AXVORA Studio is the optional graphical developer experience for composing and
operating AXVORA projects. This repository establishes the product boundary;
it intentionally contains no GUI implementation or runtime package yet.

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
