//! Shared limits, MIME types, navigation, and static page assets.

pub const DEFAULT_PORT: u16 = 8765;
pub const DEFAULT_BIND: &str = "127.0.0.1";
pub const DEFAULT_TIMEOUT_SECS: u64 = 10;
pub const MAX_CLI_BYTES: usize = 64 * 1024;
pub const MAX_PAGE_BYTES: usize = 256 * 1024;
pub const MAX_EDIT_BYTES: usize = 64 * 1024;
pub const TOKEN_TTL_SECS: u64 = 15 * 60;
pub const MAX_PENDING_TOKENS: usize = 32;
pub const ALLOWED_CONFIG_FILES: &[&str] = &["axvora.toml"];
pub const BACKUP_SUFFIX: &str = ".bak";

pub const HTML: &str = "text/html; charset=utf-8";
pub const JSON: &str = "application/json; charset=utf-8";
pub const FORM: &str = "application/x-www-form-urlencoded";

pub const NAV: &[(&str, &str)] = &[
    ("/", "Overview"),
    ("/doctor", "Doctor"),
    ("/config", "Configuration"),
    ("/new", "New project"),
    ("/commands", "CLI reference"),
];

/// Descriptions mirror `axvora --help`; reference only, not a second CLI copy.
pub const COMMAND_REFERENCE: &[(&str, &str)] = &[
    ("new", "Create a standalone AXVORA application project."),
    (
        "doctor",
        "Check the application manifest, configuration, and service graph.",
    ),
    (
        "dev",
        "Run the current application with watched rebuilds, tests, and readiness checks.",
    ),
    ("test", "Run workspace tests with bounded Cargo output."),
    ("build", "Build the selected application binary."),
    ("add", "Add a capability to the current AXVORA application."),
    ("config", "Validate the application configuration file."),
    (
        "ai",
        "Inspect optional AI configuration without activating providers.",
    ),
    (
        "crypto",
        "Inspect cryptographic policy and inventory without performing crypto operations.",
    ),
    ("service", "Manage project services."),
    ("api", "Discover and exercise local development API routes."),
    (
        "resource",
        "Generate framework-aware application resources.",
    ),
    ("db", "Inspect and check configured databases."),
    ("deploy", "Generate deployment artifacts."),
];

/// Keys this workbench reads from `axvora doctor --json`.
pub const DOCTOR_CONTRACT: &str = r#"{
  "ok": true,
  "checks": [
    {
      "name": "cargo-manifest | application-config | service-graph",
      "status": "passed | failed",
      "message": "human-readable result",
      "remediation": "present only when a check failed"
    }
  ],
  "application": {
    "name": "application name",
    "environment": "environment name",
    "services": 0,
    "databases": 0,
    "remote_services": 0
  },
  "services": {
    "count": 0,
    "startup_order": ["service-name"]
  }
}"#;

pub const STYLE: &str = r#"
:root {
  color-scheme: light dark;
  --bg: #f6f5f2; --panel: #ffffff; --ink: #1c1d21; --muted: #5d616b;
  --line: #d9d6cf; --accent: #0b5d4b; --pass: #1d6b3f; --fail: #9b2c23;
  --code: #f0eee8;
}
@media (prefers-color-scheme: dark) {
  :root {
    --bg: #17181b; --panel: #1f2126; --ink: #ecebe6; --muted: #a6a8ae;
    --line: #34373e; --accent: #7fd6bd; --pass: #78d39b; --fail: #ff8b80;
    --code: #141518;
  }
}
* { box-sizing: border-box; }
body {
  margin: 0; background: var(--bg); color: var(--ink);
  font: 16px/1.55 ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif;
}
header.top {
  display: flex; flex-wrap: wrap; gap: .75rem 1.5rem; align-items: baseline;
  justify-content: space-between; padding: 1rem 1.5rem;
  border-bottom: 1px solid var(--line); background: var(--panel);
}
.brand { margin: 0; font-weight: 700; letter-spacing: .08em; }
.brand span { color: var(--accent); font-weight: 500; }
nav { display: flex; flex-wrap: wrap; gap: 1rem; }
nav a { color: var(--muted); text-decoration: none; }
nav a:hover, nav a:focus-visible { color: var(--accent); text-decoration: underline; }
main { max-width: 64rem; margin: 0 auto; padding: 1.5rem; }
h1 { font-size: clamp(1.6rem, 3vw, 2.3rem); line-height: 1.15; margin: .5rem 0 .25rem; }
h2 { font-size: 1.05rem; margin: 0 0 .6rem; }
.lede { color: var(--muted); margin-top: 0; }
.card {
  background: var(--panel); border: 1px solid var(--line); border-radius: .6rem;
  padding: 1rem 1.1rem; margin: 1rem 0;
}
.card.fail { border-left: 4px solid var(--fail); }
.card.pass { border-left: 4px solid var(--pass); }
.facts { display: grid; gap: .5rem; margin: 1rem 0; }
.facts > div { display: flex; flex-wrap: wrap; gap: .5rem 1rem; }
.facts dt { min-width: 8rem; color: var(--muted); }
.facts dd { margin: 0; }
code, pre { font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; }
code { background: var(--code); padding: .1rem .3rem; border-radius: .25rem; }
pre {
  background: var(--code); border: 1px solid var(--line); border-radius: .5rem;
  padding: .8rem; overflow: auto; max-height: 32rem; white-space: pre-wrap;
  word-break: break-word;
}
ul.checks { list-style: none; padding: 0; margin: 0; }
ul.checks li { padding: .55rem 0; border-top: 1px solid var(--line); }
ul.checks li:first-child { border-top: 0; }
.pass strong { color: var(--pass); }
.fail strong { color: var(--fail); }
.badge {
  display: inline-block; border: 1px solid currentColor; border-radius: 999px;
  padding: .05rem .6rem; font-size: .85rem; font-weight: 600;
}
.badge.pass { color: var(--pass); }
.badge.fail { color: var(--fail); }
.hint, .muted { color: var(--muted); }
.error { color: var(--fail); }
table { width: 100%; border-collapse: collapse; }
th, td { text-align: left; padding: .4rem .5rem; border-top: 1px solid var(--line); vertical-align: top; }
th { color: var(--muted); font-weight: 600; }
footer { max-width: 64rem; margin: 0 auto; padding: 0 1.5rem 2rem; color: var(--muted); font-size: .9rem; }
textarea {
  width: 100%; min-height: 18rem; resize: vertical; padding: .8rem;
  border: 1px solid var(--line); border-radius: .5rem; background: var(--code);
  color: var(--ink); font: 14px/1.5 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
}
button {
  font: inherit; font-weight: 600; padding: .5rem 1rem; cursor: pointer;
  color: var(--panel); background: var(--accent); border: 0; border-radius: .4rem;
}
label { font-weight: 600; }
.banner { border-left: 4px solid var(--accent); padding: .6rem .9rem; margin: 1rem 0; background: var(--panel); }
@media (max-width: 40rem) { header.top, main { padding-left: 1rem; padding-right: 1rem; } }
"#;

pub const CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; \
form-action 'self'; frame-ancestors 'none'";
