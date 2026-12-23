#!/usr/bin/env python3
"""AXVORA Studio workbench: an optional, local-first web view of a project.

The workbench renders the existing AXVORA CLI's own output (``doctor --json``,
``new --help``, ``--help``) plus documented JSON contracts. It never shells out
through a shell and has no dependencies outside the Python standard library.

It is read-only by default. With ``--allow-edit`` it can also inspect and edit
``axvora.toml`` in the project root: edits are path-confined, validated by the
real ``axvora config check``, token-confirmed, size-bounded, and written
atomically with a ``.bak`` backup.

Run ``python3 server.py`` from a project directory, or pass ``--project``.
"""

from __future__ import annotations

import argparse
import html
import ipaddress
import json
import os
import secrets
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
from dataclasses import dataclass, field, replace
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Callable, Mapping, Sequence
from urllib.parse import parse_qs, urlsplit

DEFAULT_PORT = 8765
DEFAULT_BIND = "127.0.0.1"
DEFAULT_TIMEOUT = 10
MAX_CLI_BYTES = 64 * 1024
MAX_PAGE_BYTES = 256 * 1024
MAX_EDIT_BYTES = 64 * 1024
TOKEN_TTL_SECONDS = 15 * 60
MAX_PENDING_TOKENS = 32
ALLOWED_CONFIG_FILES = ("axvora.toml",)
BACKUP_SUFFIX = ".bak"

HTML = "text/html; charset=utf-8"
JSON = "application/json; charset=utf-8"
FORM = "application/x-www-form-urlencoded"

# HTTPStatus renamed 413/422 in newer Python releases; construct by code so the
# workbench keeps working on older interpreters.
TOO_LARGE = HTTPStatus(413)
UNPROCESSABLE = HTTPStatus(422)

NAV = (
    ("/", "Overview"),
    ("/doctor", "Doctor"),
    ("/config", "Configuration"),
    ("/new", "New project"),
    ("/commands", "CLI reference"),
)

# Descriptions mirror `axvora --help`; they are a reference, not a second copy
# of the CLI's behaviour.
COMMAND_REFERENCE = (
    ("new", "Create a standalone AXVORA application project."),
    ("doctor", "Check the application manifest, configuration, and service graph."),
    (
        "dev",
        "Run the current application with watched rebuilds, tests, and readiness checks.",
    ),
    ("test", "Run workspace tests with bounded Cargo output."),
    ("build", "Build the selected application binary."),
    ("add", "Add a capability to the current AXVORA application."),
    ("config", "Validate the application configuration file."),
    ("ai", "Inspect optional AI configuration without activating providers."),
    (
        "crypto",
        "Inspect cryptographic policy and inventory without performing crypto operations.",
    ),
    ("service", "Manage project services."),
    ("api", "Discover and exercise local development API routes."),
    ("resource", "Generate framework-aware application resources."),
    ("db", "Inspect and check configured databases."),
    ("deploy", "Generate deployment artifacts."),
)

# The keys this workbench reads from `axvora doctor --json`.
DOCTOR_CONTRACT = """{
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
}"""

STYLE = """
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
"""


def e(value: object) -> str:
    """HTML-escape a dynamic value, including quotes."""
    return html.escape("" if value is None else str(value), quote=True)


def pre(text: str) -> str:
    return f"<pre><code>{e(text)}</code></pre>"


def _clip(data: bytes, limit: int) -> tuple[bytes, bool]:
    if len(data) <= limit:
        return data, False
    return data[:limit], True


@dataclass(frozen=True)
class CliResult:
    command: tuple[str, ...]
    returncode: int | None = None
    stdout: str = ""
    stderr: str = ""
    error: str | None = None
    truncated: bool = False

    @property
    def ran(self) -> bool:
        return self.error is None and self.returncode is not None


def run_cli(
    binary: Path | None,
    args: Sequence[str],
    cwd: Path,
    *,
    timeout: int = DEFAULT_TIMEOUT,
    max_bytes: int = MAX_CLI_BYTES,
) -> CliResult:
    """Run the CLI without a shell, with a timeout and a bounded output size."""
    command = (str(binary) if binary is not None else "axvora", *args)
    if binary is None:
        return CliResult(
            command=command,
            error="AXVORA CLI not found. Pass --bin, set AXVORA_BIN, or put axvora on PATH.",
        )
    try:
        completed = subprocess.run(
            [str(binary), *args],
            cwd=str(cwd),
            capture_output=True,
            timeout=timeout,
            check=False,
        )
    except subprocess.TimeoutExpired:
        return CliResult(command=command, error=f"Command timed out after {timeout}s.")
    except FileNotFoundError:
        return CliResult(command=command, error=f"Executable not found: {binary}")
    except OSError as exc:
        return CliResult(command=command, error=f"Could not run the AXVORA CLI: {exc}")
    stdout, out_clipped = _clip(completed.stdout, max_bytes)
    stderr, err_clipped = _clip(completed.stderr, max_bytes)
    return CliResult(
        command=command,
        returncode=completed.returncode,
        stdout=stdout.decode(errors="replace"),
        stderr=stderr.decode(errors="replace"),
        truncated=out_clipped or err_clipped,
    )


def find_cli(explicit: str | None, project_dir: Path) -> Path | None:
    """Resolve the AXVORA binary: --bin, AXVORA_BIN, PATH, then sibling checkouts."""
    candidates: list[Path] = []
    if explicit:
        candidates.append(Path(explicit).expanduser())
    from_env = os.environ.get("AXVORA_BIN")
    if from_env:
        candidates.append(Path(from_env).expanduser())
    on_path = shutil.which("axvora")
    if on_path:
        candidates.append(Path(on_path))
    roots = {project_dir.resolve(), Path(__file__).resolve().parent}
    for root in roots:
        for base in (root, *root.parents[:3]):
            for profile in ("debug", "release"):
                candidates.append(base / "axvora" / "target" / profile / "axvora")
                candidates.append(base / "target" / profile / "axvora")
    for candidate in candidates:
        try:
            if candidate.is_file() and os.access(candidate, os.X_OK):
                return candidate.resolve()
        except OSError:
            continue
    return None


@dataclass
class Workbench:
    project_dir: Path
    cli: Path | None
    timeout: int = DEFAULT_TIMEOUT
    max_bytes: int = MAX_CLI_BYTES
    runner: Callable[..., CliResult] = run_cli
    allow_edit: bool = False
    _tokens: dict[str, float] = field(default_factory=dict, repr=False)
    _token_lock: threading.Lock = field(
        default_factory=threading.Lock, repr=False, compare=False
    )

    def run(self, *args: str) -> CliResult:
        return self.runner(
            self.cli,
            args,
            self.project_dir,
            timeout=self.timeout,
            max_bytes=self.max_bytes,
        )

    def issue_token(self) -> str:
        """Mint a single-use confirmation token for one edit form."""
        token = secrets.token_urlsafe(32)
        now = time.monotonic()
        with self._token_lock:
            for key, expiry in list(self._tokens.items()):
                if expiry <= now:
                    del self._tokens[key]
            while len(self._tokens) >= MAX_PENDING_TOKENS:
                self._tokens.pop(next(iter(self._tokens)))
            self._tokens[token] = now + TOKEN_TTL_SECONDS
        return token

    def consume_token(self, token: str | None) -> bool:
        """Validate and burn a token; a token never authorises a second edit."""
        if not token:
            return False
        now = time.monotonic()
        with self._token_lock:
            expiry = self._tokens.pop(token, None)
        return expiry is not None and expiry > now


class EditRejected(Exception):
    """A configuration edit refused before anything was written."""

    def __init__(self, status: int, message: str) -> None:
        super().__init__(message)
        self.status = int(status)
        self.message = message


def is_loopback_hostname(hostname: str | None) -> bool:
    """True only for literal loopback names/IPs; never resolves DNS."""
    if not hostname:
        return False
    if hostname in {"localhost", "localhost."}:
        return True
    try:
        return ipaddress.ip_address(hostname.strip("[]")).is_loopback
    except ValueError:
        return False


def check_request_origin(
    host_header: str | None, origin_header: str | None = None
) -> str | None:
    """Validate Host (DNS-rebinding defence) and, when present, Origin (CSRF)."""
    if not host_header:
        return "Missing Host header."
    host = urlsplit(f"//{host_header}")
    try:
        hostname, host_port = host.hostname, host.port
    except ValueError:
        return "Malformed Host header."
    if not is_loopback_hostname(hostname):
        return f"Unexpected Host header: {host_header!r}. Only loopback hosts are accepted."
    if origin_header is None:
        return None
    origin = urlsplit(origin_header)
    try:
        origin_port = origin.port
    except ValueError:
        return "Malformed Origin header."
    if origin.scheme != "http" or not is_loopback_hostname(origin.hostname):
        return "Cross-origin request rejected: Origin must be this loopback workbench."
    if origin.hostname != hostname or origin_port != host_port:
        return "Cross-origin request rejected: Origin does not match Host."
    return None


def resolve_config_target(project_dir: Path, relative: str | None) -> Path:
    """Resolve a documented config file inside the project root, canonically.

    Rejects absolute paths, traversal, subdirectories, symlinks, and any path
    whose resolved location is not directly inside the project root.
    """
    name = (relative or "").strip()
    if not name:
        raise EditRejected(
            HTTPStatus.BAD_REQUEST, "A configuration file name is required."
        )
    if "\x00" in name:
        raise EditRejected(HTTPStatus.BAD_REQUEST, "The path contains a NUL byte.")
    raw = Path(name)
    if raw.is_absolute():
        raise EditRejected(HTTPStatus.BAD_REQUEST, "Absolute paths are not allowed.")
    if len(raw.parts) != 1 or raw.name != name or ".." in raw.parts:
        raise EditRejected(
            HTTPStatus.BAD_REQUEST,
            "Only a documented configuration file name in the project root is allowed.",
        )
    if raw.name not in ALLOWED_CONFIG_FILES:
        raise EditRejected(
            HTTPStatus.BAD_REQUEST,
            f"Only {', '.join(ALLOWED_CONFIG_FILES)} may be edited.",
        )
    root = project_dir.resolve()
    target = root / raw.name
    if target.is_symlink():
        raise EditRejected(HTTPStatus.BAD_REQUEST, "Symbolic links are not editable.")
    resolved = target.resolve()
    if not resolved.is_relative_to(root) or resolved.parent != root:
        raise EditRejected(
            HTTPStatus.BAD_REQUEST, "The path escapes the project directory."
        )
    return resolved


def validate_config_content(
    workbench: Workbench, target: Path, content: str
) -> CliResult:
    """Validate proposed content with the real CLI, never a Python copy of it."""
    fd, temp_name = tempfile.mkstemp(
        prefix=f".{target.name}.studio-", suffix=".tmp", dir=target.parent
    )
    temp_path = Path(temp_name)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="") as handle:
            handle.write(content)
            handle.flush()
            os.fsync(handle.fileno())
        result = workbench.run("config", "check", "--file", str(temp_path))
    finally:
        temp_path.unlink(missing_ok=True)
    # The temp name is noise; diagnostics should name the file the user edits.
    return replace(
        result,
        stdout=result.stdout.replace(str(temp_path), str(target)),
        stderr=result.stderr.replace(str(temp_path), str(target)),
    )


def write_config_atomically(target: Path, content: str) -> Path | None:
    """Write via same-directory temp + rename, keeping a .bak of the old file."""
    data = content.encode("utf-8")
    backup: Path | None = None
    if target.exists():
        backup = target.with_name(target.name + BACKUP_SUFFIX)
        shutil.copy2(target, backup)
    fd, temp_name = tempfile.mkstemp(
        prefix=f".{target.name}.studio-", suffix=".tmp", dir=target.parent
    )
    temp_path = Path(temp_name)
    try:
        with os.fdopen(fd, "wb") as handle:
            handle.write(data)
            handle.flush()
            os.fsync(handle.fileno())
        if target.exists():
            os.chmod(temp_path, target.stat().st_mode & 0o777)
        os.replace(temp_path, target)
    except BaseException:
        temp_path.unlink(missing_ok=True)
        raise
    return backup


@dataclass(frozen=True)
class EditOutcome:
    status: int
    title: str
    message: str
    diagnostics: str = ""
    wrote: bool = False


def apply_config_edit(
    workbench: Workbench,
    relative: str | None,
    content: str | None,
    token: str | None,
) -> EditOutcome:
    """Validate and apply one guarded edit; every refusal writes nothing."""
    if not workbench.allow_edit:
        return EditOutcome(
            HTTPStatus.FORBIDDEN,
            "Editing disabled",
            "The workbench is read-only by default; restart it with --allow-edit.",
        )
    if not workbench.consume_token(token):
        return EditOutcome(
            HTTPStatus.FORBIDDEN,
            "Confirmation token rejected",
            "The token is missing, expired, or already used. Reload the configuration page.",
        )
    if content is None:
        return EditOutcome(
            HTTPStatus.BAD_REQUEST,
            "Missing content",
            "The form did not include 'content'.",
        )
    encoded = content.encode("utf-8")
    if len(encoded) > MAX_EDIT_BYTES:
        return EditOutcome(
            TOO_LARGE,
            "Edit too large",
            f"The proposed content is {len(encoded)} bytes; the limit is {MAX_EDIT_BYTES}.",
        )
    try:
        target = resolve_config_target(workbench.project_dir, relative)
    except EditRejected as exc:
        return EditOutcome(exc.status, "Edit rejected", exc.message)
    validation = validate_config_content(workbench, target, content)
    if validation.error:
        return EditOutcome(
            HTTPStatus.SERVICE_UNAVAILABLE,
            "Cannot validate",
            f"{validation.error} The edit was not applied.",
        )
    if validation.returncode != 0:
        diagnostics = (validation.stderr or validation.stdout).strip()
        return EditOutcome(
            UNPROCESSABLE,
            "Configuration is invalid",
            "The AXVORA CLI rejected the proposed content; nothing was written.",
            diagnostics=diagnostics
            or f"The CLI exited with code {validation.returncode}.",
        )
    try:
        backup = write_config_atomically(target, content)
    except OSError as exc:
        return EditOutcome(
            HTTPStatus.INTERNAL_SERVER_ERROR,
            "Write failed",
            f"The existing file was left untouched: {exc}",
        )
    detail = f"Saved {target.name} ({len(encoded)} bytes)."
    if backup is not None:
        detail += f" The previous version is in {backup.name}."
    return EditOutcome(HTTPStatus.OK, "Configuration saved", detail, wrote=True)


def _form_value(fields: Mapping[str, list[str]], name: str) -> str | None:
    values = fields.get(name)
    return values[0] if values else None


def process_post(
    workbench: Workbench,
    path: str,
    headers: Mapping[str, str],
    body: bytes,
) -> EditOutcome:
    """Route and validate a POST independently of the HTTP socket layer."""
    if path != "/config":
        return EditOutcome(
            HTTPStatus.METHOD_NOT_ALLOWED,
            "Method not allowed",
            "Only GET and HEAD are supported outside the configuration editor.",
        )
    origin_error = check_request_origin(headers.get("Host"), headers.get("Origin"))
    if origin_error:
        return EditOutcome(
            HTTPStatus.FORBIDDEN, "Request origin rejected", origin_error
        )
    if not headers.get("Content-Type", "").lower().startswith(FORM):
        return EditOutcome(
            HTTPStatus.UNSUPPORTED_MEDIA_TYPE,
            "Unsupported content type",
            f"Submit the form as {FORM}.",
        )
    if len(body) > MAX_EDIT_BYTES:
        return EditOutcome(
            TOO_LARGE,
            "Edit too large",
            f"The request body exceeds {MAX_EDIT_BYTES} bytes.",
        )
    try:
        fields = parse_qs(
            body.decode("utf-8"), keep_blank_values=True, max_num_fields=10
        )
    except (UnicodeDecodeError, ValueError) as exc:
        return EditOutcome(
            HTTPStatus.BAD_REQUEST,
            "Malformed form",
            f"Could not parse the form body: {exc}",
        )
    if any(len(fields.get(name, [])) > 1 for name in ("token", "path", "content")):
        return EditOutcome(
            HTTPStatus.BAD_REQUEST,
            "Malformed form",
            "Each form field may appear only once.",
        )
    return apply_config_edit(
        workbench,
        _form_value(fields, "path"),
        _form_value(fields, "content"),
        _form_value(fields, "token"),
    )


@dataclass(frozen=True)
class DoctorView:
    result: CliResult
    report: dict[str, object] | None
    parse_error: str | None = None


def load_doctor(workbench: Workbench) -> DoctorView:
    result = workbench.run("doctor", "--json")
    if result.error:
        return DoctorView(result=result, report=None)
    text = result.stdout.strip()
    if not text:
        return DoctorView(
            result=result, report=None, parse_error="The CLI returned no JSON output."
        )
    try:
        report = json.loads(text)
    except json.JSONDecodeError as exc:
        return DoctorView(
            result=result,
            report=None,
            parse_error=f"Could not parse doctor JSON: {exc.msg} (line {exc.lineno}).",
        )
    if not isinstance(report, dict):
        return DoctorView(
            result=result, report=None, parse_error="Doctor JSON was not an object."
        )
    return DoctorView(result=result, report=report)


def render_page(title: str, body: str, *, subtitle: str | None = None) -> str:
    nav = "".join(f'<a href="{e(href)}">{e(label)}</a>' for href, label in NAV)
    lede = f'<p class="lede">{e(subtitle)}</p>' if subtitle else ""
    return f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{e(title)} · AXVORA Studio</title>
<style>{STYLE}</style>
</head>
<body>
<header class="top">
  <p class="brand">AXVORA <span>/ STUDIO</span></p>
  <nav>{nav}</nav>
</header>
<main>
  <h1>{e(title)}</h1>
  {lede}
  {body}
</main>
<footer>Optional, local-first workbench. Read-only by default; guarded editing is opt-in. No telemetry, no external assets.</footer>
</body>
</html>"""


def card(title: str, body: str, *, tone: str = "plain") -> str:
    return f'<section class="card {e(tone)}"><h2>{e(title)}</h2>{body}</section>'


def render_check_list(checks: Sequence[object]) -> str:
    items: list[str] = []
    for check in checks:
        if not isinstance(check, dict):
            continue
        passed = check.get("status") == "passed"
        remediation = check.get("remediation")
        hint = f'<br><span class="hint">{e(remediation)}</span>' if remediation else ""
        items.append(
            f'<li class="{"pass" if passed else "fail"}">'
            f"<strong>{e(check.get('name', 'check'))}</strong>: {e(check.get('message', ''))}"
            f"{hint}</li>"
        )
    if not items:
        return '<p class="muted">No checks were reported.</p>'
    return f'<ul class="checks">{"".join(items)}</ul>'


def render_doctor_summary(view: DoctorView) -> str:
    if view.result.error:
        return card(
            "Readiness",
            f'<p class="error">{e(view.result.error)}</p>'
            '<p class="muted">The documented JSON contract is on the CLI reference page.</p>',
            tone="fail",
        )
    if view.report is None:
        raw = view.result.stdout or view.result.stderr
        return card(
            "Readiness",
            f'<p class="error">{e(view.parse_error or "No doctor report.")}</p>{pre(raw)}',
            tone="fail",
        )
    report = view.report
    ok = report.get("ok") is True
    badge = (
        '<span class="badge pass">ready</span>'
        if ok
        else '<span class="badge fail">issues found</span>'
    )
    checks = report.get("checks")
    application = report.get("application")
    services = report.get("services")
    details: list[str] = []
    if isinstance(application, dict):
        details.append(
            "<p>Application "
            f"<strong>{e(application.get('name', 'unnamed'))}</strong> "
            f"({e(application.get('environment', 'unknown environment'))}): "
            f"{e(application.get('services', 0))} services, "
            f"{e(application.get('databases', 0))} databases, "
            f"{e(application.get('remote_services', 0))} remote services.</p>"
        )
    if isinstance(services, dict):
        order = services.get("startup_order")
        order_text = (
            ", ".join(e(item) for item in order)
            if isinstance(order, list) and order
            else "none"
        )
        details.append(
            f"<p>Services: {e(services.get('count', 0))}. Startup order: {order_text}.</p>"
        )
    exit_note = ""
    if view.result.returncode not in (None, 0):
        exit_note = (
            f'<p class="muted">The CLI exited with code {e(view.result.returncode)}; '
            "a non-zero doctor exit means issues were found.</p>"
        )
    body = (
        f"<p>{badge}</p>"
        f"{render_check_list(checks if isinstance(checks, list) else [])}"
        f"{''.join(details)}"
        f"{exit_note}"
    )
    return card("Readiness", body, tone="pass" if ok else "fail")


def render_doctor_json(view: DoctorView) -> str:
    if view.report is None:
        return pre(view.result.stdout or view.result.stderr or view.result.error or "")
    return pre(json.dumps(view.report, indent=2, sort_keys=True))


def render_dashboard(workbench: Workbench) -> str:
    cli = (
        f"<code>{e(workbench.cli)}</code>"
        if workbench.cli is not None
        else '<span class="error">not found</span>'
    )
    view = load_doctor(workbench)
    mode = (
        "Guarded editing enabled (--allow-edit): axvora.toml can be edited after CLI validation."
        if workbench.allow_edit
        else "Read-only: the workbench does not write project files (pass --allow-edit to edit axvora.toml)."
    )
    edit_note = (
        "Edit axvora.toml on the configuration page; the CLI validates it first."
        if workbench.allow_edit
        else "Editing project configuration needs --allow-edit."
    )
    body = f"""
<dl class="facts">
  <div><dt>Project</dt><dd><code>{e(workbench.project_dir)}</code></dd></div>
  <div><dt>AXVORA CLI</dt><dd>{cli}</dd></div>
  <div><dt>Mode</dt><dd>{e(mode)}</dd></div>
</dl>
{render_doctor_summary(view)}
{card("What you can do here", f'<ul><li>Inspect doctor readiness and the service startup order.</li><li>Inspect <code>axvora.toml</code> and its validation on the <a href="/config">configuration</a> page.</li><li>Read the <code>new</code> command\'s options.</li><li>Review the CLI command list and the doctor JSON contract.</li></ul><p class="muted">{e(edit_note)}</p>')}
"""
    return render_page(
        "Developer workbench",
        body,
        subtitle="Inspect an AXVORA project using the CLI's own machine-readable output.",
    )


def render_doctor_page(workbench: Workbench) -> str:
    view = load_doctor(workbench)
    command = " ".join(view.result.command)
    details = (
        f'<p class="muted">Command: <code>{e(command)}</code> in '
        f"<code>{e(workbench.project_dir)}</code>"
        + (
            f" · exit code {e(view.result.returncode)}"
            if view.result.returncode is not None
            else ""
        )
        + (
            f" · output truncated at {e(workbench.max_bytes)} bytes"
            if view.result.truncated
            else ""
        )
        + "</p>"
    )
    body = (
        details
        + render_doctor_summary(view)
        + card("Full doctor JSON", render_doctor_json(view))
        + card("JSON contract", pre(DOCTOR_CONTRACT))
    )
    return render_page(
        "Doctor", body, subtitle="Readiness checks from axvora doctor --json."
    )


def render_new_page(workbench: Workbench) -> str:
    result = workbench.run("new", "--help")
    if result.error:
        captured = card(
            "CLI help", f'<p class="error">{e(result.error)}</p>', tone="fail"
        )
    elif result.returncode == 0:
        captured = card(
            "CLI help",
            f'<p class="muted">Captured from <code>{e(" ".join(result.command))}</code>.</p>'
            f"{pre(result.stdout)}",
        )
    else:
        captured = card(
            "CLI help",
            f'<p class="error">The CLI exited with code {e(result.returncode)}.</p>'
            f"{pre(result.stdout or result.stderr)}",
            tone="fail",
        )
    body = f"""
{captured}
{card("Documented invocation", pre("axvora new <NAME> [--directory <DIRECTORY>] [--sqlite] [--runtime-path <RUNTIME_PATH>]"))}
{card("What this page does", "<p>It runs <code>axvora new --help</code> and shows the result. It does not create a project and it does not modify the current directory.</p>")}
"""
    return render_page(
        "New project",
        body,
        subtitle="The real options for axvora new, straight from the CLI.",
    )


def render_commands_page(workbench: Workbench) -> str:
    rows = "".join(
        f'<tr><th scope="row"><code>{e(name)}</code></th><td>{e(description)}</td></tr>'
        for name, description in COMMAND_REFERENCE
    )
    help_result = workbench.run("--help")
    if help_result.error:
        help_block = card(
            "Live CLI help",
            f'<p class="error">{e(help_result.error)}</p>'
            '<p class="muted">The reference below is documented, not captured.</p>',
            tone="fail",
        )
    elif help_result.returncode == 0:
        help_block = card(
            "Live CLI help",
            f'<p class="muted">Captured from <code>{e(" ".join(help_result.command))}</code>.</p>'
            f"{pre(help_result.stdout)}",
        )
    else:
        help_block = card(
            "Live CLI help",
            f'<p class="error">The CLI exited with code {e(help_result.returncode)}.</p>'
            f"{pre(help_result.stdout or help_result.stderr)}",
            tone="fail",
        )
    body = f"""
{help_block}
{card("Command reference", f"<table><thead><tr><th>Command</th><th>Purpose</th></tr></thead><tbody>{rows}</tbody></table>")}
{card("axvora doctor --json contract", pre(DOCTOR_CONTRACT) + '<p class="muted">The workbench reads only these keys. A non-zero exit code still carries a report when checks fail.</p>')}
{card("Scripting note", "<p>Only the doctor contract is consumed here. For other commands, prefer their documented <code>--json</code> flags over scraping human output.</p>")}
"""
    return render_page(
        "CLI reference",
        body,
        subtitle="Documented commands and the JSON contract the workbench relies on.",
    )


def _read_text_bounded(path: Path, limit: int) -> tuple[str, bool, str | None]:
    try:
        with path.open("rb") as handle:
            data = handle.read(limit + 1)
    except OSError as exc:
        return "", False, str(exc)
    truncated = len(data) > limit
    return data[:limit].decode("utf-8", errors="replace"), truncated, None


def render_config_page(workbench: Workbench) -> str:
    name = ALLOWED_CONFIG_FILES[0]
    root = workbench.project_dir.resolve()
    path_note = ""
    target: Path | None = None
    try:
        target = resolve_config_target(root, name)
    except EditRejected as exc:
        path_note = exc.message

    content = ""
    truncated = False
    read_error: str | None = None
    exists = target is not None and target.exists()
    if target is not None and exists:
        content, truncated, read_error = _read_text_bounded(target, MAX_EDIT_BYTES)

    if exists and target is not None:
        check = workbench.run("config", "check", "--file", str(target))
        if check.error:
            validation = card(
                "Current validation",
                f'<p class="error">{e(check.error)}</p>',
                tone="fail",
            )
        elif check.returncode == 0:
            output = check.stdout.strip()
            validation = card(
                "Current validation",
                '<p><span class="badge pass">valid</span></p>'
                + (pre(output) if output else ""),
                tone="pass",
            )
        else:
            diagnostics = (check.stderr or check.stdout).strip()
            validation = card(
                "Current validation",
                '<p><span class="badge fail">invalid</span></p>'
                + pre(diagnostics or f"exit code {check.returncode}"),
                tone="fail",
            )
    else:
        validation = card(
            "Current validation",
            f'<p class="muted">No {e(name)} in this project yet.</p>',
        )

    if read_error:
        inspection = card(
            "Current file",
            f'<p class="error">Could not read the file: {e(read_error)}</p>',
            tone="fail",
        )
    elif exists:
        note = (
            f'<p class="muted">Showing the first {MAX_EDIT_BYTES} bytes.</p>'
            if truncated
            else ""
        )
        inspection = card("Current file", pre(content) + note)
    else:
        inspection = card("Current file", '<p class="muted">Not present.</p>')

    if not workbench.allow_edit:
        editing = card(
            "Edit configuration",
            '<p class="muted">Editing is disabled. The workbench is read-only by '
            "default; restart it with <code>--allow-edit</code> to enable guarded "
            "edits.</p>",
        )
    elif path_note:
        editing = card(
            "Edit configuration", f'<p class="error">{e(path_note)}</p>', tone="fail"
        )
    elif truncated:
        editing = card(
            "Edit configuration",
            f'<p class="error">The file exceeds the {MAX_EDIT_BYTES}-byte edit '
            "limit; edit it with a text editor.</p>",
            tone="fail",
        )
    else:
        token = workbench.issue_token()
        editing = card(
            "Edit configuration",
            f"""<form method="post" action="/config">
  <input type="hidden" name="token" value="{e(token)}">
  <input type="hidden" name="path" value="{e(name)}">
  <p><label for="content">Proposed <code>{e(name)}</code></label></p>
  <textarea id="content" name="content" rows="24" spellcheck="false">{e(content)}</textarea>
  <p><button type="submit">Validate and save</button></p>
</form>
<p class="muted">The AXVORA CLI validates the content before anything is written.
The current file is copied to <code>{e(name + BACKUP_SUFFIX)}</code> and replaced
atomically (temp file + rename).</p>""",
        )

    facts = f"""
<dl class="facts">
  <div><dt>Project</dt><dd><code>{e(workbench.project_dir)}</code></dd></div>
  <div><dt>Editable file</dt><dd><code>{e(name)}</code></dd></div>
  <div><dt>Mode</dt><dd>{"Guarded editing enabled (--allow-edit)." if workbench.allow_edit else "Read-only (editing needs --allow-edit)."}</dd></div>
</dl>"""
    limits = card(
        "Limits",
        "<ul>"
        "<li>Loopback only, with no authentication: do not expose this workbench "
        "to an untrusted network.</li>"
        f"<li>Only {e(', '.join(ALLOWED_CONFIG_FILES))} in the project root can be "
        "edited; traversal, subdirectories, and symlinks are rejected.</li>"
        f"<li>Requests are bounded at {MAX_EDIT_BYTES} bytes and need a single-use "
        "confirmation token plus a loopback Host header.</li>"
        "<li>Content is validated by <code>axvora config check</code>; the "
        "workbench never re-implements that validation.</li>"
        "</ul>",
    )
    body = facts + validation + inspection + editing + limits
    return render_page(
        "Configuration",
        body,
        subtitle="Inspect axvora.toml, and edit it through the CLI's own validation.",
    )


def render_edit_outcome(outcome: EditOutcome) -> str:
    tone = "pass" if outcome.status == HTTPStatus.OK else "fail"
    parts = [f"<p>{e(outcome.message)}</p>"]
    if outcome.diagnostics:
        parts.append("<h2>CLI diagnostics</h2>")
        parts.append(pre(outcome.diagnostics))
    parts.append('<p><a href="/config">Back to configuration</a></p>')
    return render_page(outcome.title, card(outcome.title, "".join(parts), tone=tone))


def render_not_found(path: str) -> str:
    body = (
        f"<p>No page at <code>{e(path)}</code>.</p>"
        '<p>Try the <a href="/">overview</a> or the <a href="/commands">CLI reference</a>.</p>'
    )
    return render_page("Not found", body)


def render_error_page(title: str, message: str) -> str:
    return render_page(title, f'<p class="error">{e(message)}</p>')


def _encode(text: str) -> bytes:
    return text.encode("utf-8", errors="replace")


def dispatch(workbench: Workbench, path: str) -> tuple[int, str, bytes]:
    """Route a GET path to (status, content type, body). Pure enough to unit test."""
    if path == "/":
        return HTTPStatus.OK, HTML, _encode(render_dashboard(workbench))
    if path == "/doctor":
        return HTTPStatus.OK, HTML, _encode(render_doctor_page(workbench))
    if path == "/config":
        return HTTPStatus.OK, HTML, _encode(render_config_page(workbench))
    if path == "/new":
        return HTTPStatus.OK, HTML, _encode(render_new_page(workbench))
    if path == "/commands":
        return HTTPStatus.OK, HTML, _encode(render_commands_page(workbench))
    if path == "/api/doctor":
        view = load_doctor(workbench)
        if view.result.error:
            return (
                HTTPStatus.SERVICE_UNAVAILABLE,
                JSON,
                _encode(json.dumps({"ok": False, "error": view.result.error})),
            )
        if view.report is None:
            return (
                HTTPStatus.BAD_GATEWAY,
                JSON,
                _encode(
                    json.dumps({"ok": False, "error": view.parse_error or "No report."})
                ),
            )
        return HTTPStatus.OK, JSON, _encode(json.dumps(view.report, sort_keys=True))
    if path == "/healthz":
        return (
            HTTPStatus.OK,
            JSON,
            _encode(json.dumps({"ok": True, "service": "axvora-studio-workbench"})),
        )
    return HTTPStatus.NOT_FOUND, HTML, _encode(render_not_found(path))


class WorkbenchHandler(BaseHTTPRequestHandler):
    workbench: Workbench
    server_version = "AXVORAStudio/0.1"
    sys_version = ""

    def do_GET(self) -> None:  # noqa: N802 - http.server API
        self._handle(head_only=False)

    def do_HEAD(self) -> None:  # noqa: N802 - http.server API
        self._handle(head_only=True)

    def do_POST(self) -> None:  # noqa: N802 - http.server API
        path = urlsplit(self.path).path or "/"
        if path != "/config":
            self._method_not_allowed()
            return
        body = self._read_body(MAX_EDIT_BYTES)
        if body is None:
            return
        try:
            outcome = process_post(self.workbench, path, self.headers, body)
        except Exception as exc:  # keep one broken request from killing the thread
            outcome = EditOutcome(
                HTTPStatus.INTERNAL_SERVER_ERROR,
                "Internal error",
                f"{type(exc).__name__}: {exc}",
            )
        self._send_outcome(outcome)

    def do_PUT(self) -> None:  # noqa: N802 - http.server API
        self._method_not_allowed()

    def do_DELETE(self) -> None:  # noqa: N802 - http.server API
        self._method_not_allowed()

    def do_PATCH(self) -> None:  # noqa: N802 - http.server API
        self._method_not_allowed()

    def _method_not_allowed(self) -> None:
        body = _encode(
            render_error_page(
                "Method not allowed", "This workbench is read-only; use GET."
            )
        )
        self.send_response(HTTPStatus.METHOD_NOT_ALLOWED)
        self.send_header("Allow", "GET, HEAD")
        self._send_common(HTML, body)
        self.wfile.write(body)

    def _read_body(self, limit: int) -> bytes | None:
        """Read at most ``limit`` bytes, or answer with an error and return None."""
        if self.headers.get("Transfer-Encoding"):
            self.close_connection = True
            self._respond_error(
                HTTPStatus.BAD_REQUEST, "Chunked request bodies are not supported."
            )
            return None
        raw_length = self.headers.get("Content-Length")
        if raw_length is None:
            self.close_connection = True
            self._respond_error(
                HTTPStatus.LENGTH_REQUIRED, "A Content-Length header is required."
            )
            return None
        try:
            length = int(raw_length)
        except ValueError:
            self.close_connection = True
            self._respond_error(
                HTTPStatus.BAD_REQUEST, "The Content-Length header is not a number."
            )
            return None
        if length < 0:
            self.close_connection = True
            self._respond_error(
                HTTPStatus.BAD_REQUEST, "The Content-Length header is negative."
            )
            return None
        if length > limit:
            # The body is deliberately not read; close instead of reusing the
            # connection with unread bytes still queued.
            self.close_connection = True
            self._respond_error(
                TOO_LARGE, f"The request body exceeds the {limit}-byte limit."
            )
            return None
        return self.rfile.read(length)

    def _respond_error(self, status: int, message: str) -> None:
        body = _encode(render_error_page(HTTPStatus(status).phrase, message))
        self.send_response(status)
        self._send_common(HTML, body)
        self.wfile.write(body)

    def _send_outcome(self, outcome: EditOutcome) -> None:
        body = _encode(render_edit_outcome(outcome))
        self.send_response(outcome.status)
        self._send_common(HTML, body)
        self.wfile.write(body)

    def _handle(self, *, head_only: bool) -> None:
        path = urlsplit(self.path).path or "/"
        if path == "/config":
            origin_error = check_request_origin(self.headers.get("Host"))
            if origin_error:
                body = _encode(
                    render_error_page("Request origin rejected", origin_error)
                )
                self.send_response(HTTPStatus.FORBIDDEN)
                self._send_common(HTML, body)
                if not head_only:
                    self.wfile.write(body)
                return
        try:
            status, content_type, body = dispatch(self.workbench, path)
        except Exception as exc:  # keep one broken request from killing the server
            status = HTTPStatus.INTERNAL_SERVER_ERROR
            content_type = HTML
            body = _encode(
                render_error_page("Internal error", f"{type(exc).__name__}: {exc}")
            )
        if len(body) > MAX_PAGE_BYTES:
            status = HTTPStatus.INTERNAL_SERVER_ERROR
            content_type = HTML
            body = _encode(
                render_error_page(
                    "Response too large", "The response exceeded the page limit."
                )
            )
        self.send_response(status)
        self._send_common(content_type, body)
        if not head_only:
            self.wfile.write(body)

    def _send_common(self, content_type: str, body: bytes) -> None:
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header(
            "Content-Security-Policy",
            "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; "
            "form-action 'self'; frame-ancestors 'none'",
        )
        self.end_headers()

    def log_message(self, format: str, *args: object) -> None:
        sys.stderr.write(f"studio: {self.address_string()} {format % args}\n")


def make_server(
    workbench: Workbench,
    bind: str = DEFAULT_BIND,
    port: int = DEFAULT_PORT,
) -> ThreadingHTTPServer:
    handler = type(
        "BoundWorkbenchHandler", (WorkbenchHandler,), {"workbench": workbench}
    )
    return ThreadingHTTPServer((bind, port), handler)


def is_loopback(bind: str) -> bool:
    if bind in {"localhost", "localhost."}:
        return True
    try:
        return ipaddress.ip_address(bind).is_loopback
    except ValueError:
        try:
            return ipaddress.ip_address(socket.gethostbyname(bind)).is_loopback
        except (OSError, ValueError):
            return False


def _fake_runner(
    binary: Path | None, args: Sequence[str], cwd: Path, *, timeout: int, max_bytes: int
) -> CliResult:
    """Small deterministic CLI used by --self-test."""
    command = (str(binary) if binary else "axvora", *args)
    if args == ("doctor", "--json"):
        return CliResult(
            command=command,
            returncode=0,
            stdout=json.dumps(
                {
                    "ok": True,
                    "checks": [
                        {
                            "name": "self-test <check>",
                            "status": "passed",
                            "message": "escaped <script>alert(1)</script>",
                        }
                    ],
                    "application": {
                        "name": "<demo>",
                        "environment": "test",
                        "services": 1,
                        "databases": 0,
                        "remote_services": 0,
                    },
                    "services": {"count": 1, "startup_order": ["<api>"]},
                }
            ),
        )
    if args == ("new", "--help") or args == ("--help",):
        return CliResult(
            command=command, returncode=0, stdout="Usage: axvora <COMMAND>\n"
        )
    return CliResult(command=command, returncode=0, stdout="")


def run_self_test() -> int:
    checks: list[tuple[str, bool, str]] = []

    def check(name: str, condition: bool, detail: str = "") -> None:
        checks.append((name, bool(condition), detail))

    check(
        "escape quotes and tags",
        e('<script>"x"&') == "&lt;script&gt;&quot;x&quot;&amp;",
    )
    page = render_page("<title>", "<p>body</p>", subtitle="<sub>")
    check("page escapes title", "<title>&lt;title&gt; · AXVORA Studio</title>" in page)
    check("page escapes subtitle", "&lt;sub&gt;" in page and "<sub>" not in page)
    workbench = Workbench(
        project_dir=Path.cwd(), cli=Path("/bin/axvora"), runner=_fake_runner
    )
    status, content_type, body = dispatch(workbench, "/doctor")
    text = body.decode()
    check("doctor route is html", status == 200 and content_type == HTML)
    check(
        "doctor output is escaped",
        "&lt;script&gt;alert(1)&lt;/script&gt;" in text
        and "<script>alert(1)</script>" not in text,
    )
    check(
        "doctor application is escaped", "&lt;demo&gt;" in text and "<demo>" not in text
    )
    check("unknown route is 404", dispatch(workbench, "/nope")[0] == 404)
    check("healthz is json", dispatch(workbench, "/healthz")[0] == 200)
    api_status, api_type, api_body = dispatch(workbench, "/api/doctor")
    check(
        "doctor api is json",
        api_status == 200 and api_type == JSON and json.loads(api_body)["ok"] is True,
    )
    missing = Workbench(project_dir=Path.cwd(), cli=None, runner=run_cli)
    check("missing CLI is honest", dispatch(missing, "/api/doctor")[0] == 503)
    check("loopback Host accepted", check_request_origin("127.0.0.1:8765") is None)
    check(
        "non-loopback Host rejected",
        check_request_origin("attacker.example:8765") is not None,
    )
    check(
        "cross-origin POST rejected",
        check_request_origin("127.0.0.1:8765", "http://attacker.example") is not None,
    )
    traversal_rejected = False
    try:
        resolve_config_target(Path.cwd(), "../escape.toml")
    except EditRejected:
        traversal_rejected = True
    check("path traversal rejected", traversal_rejected)
    token = workbench.issue_token()
    check(
        "confirmation token is single use",
        workbench.consume_token(token) and not workbench.consume_token(token),
    )
    check(
        "editing is opt-in",
        apply_config_edit(workbench, "axvora.toml", "", None).status == 403,
    )

    failed = 0
    for name, passed, detail in checks:
        print(
            f"{'PASS' if passed else 'FAIL'} {name}"
            + (f" ({detail})" if detail and not passed else "")
        )
        failed += 0 if passed else 1
    print(f"{len(checks) - failed}/{len(checks)} self-test checks passed")
    return 0 if failed == 0 else 1


def parse_args(argv: Sequence[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=(
            "AXVORA Studio workbench: an optional local web view of an AXVORA "
            "project, read-only unless --allow-edit is given."
        ),
    )
    parser.add_argument(
        "--bind",
        default=DEFAULT_BIND,
        help=f"address to bind (default: {DEFAULT_BIND})",
    )
    parser.add_argument(
        "--port",
        type=int,
        default=DEFAULT_PORT,
        help=f"port to bind (default: {DEFAULT_PORT}; 0 picks one)",
    )
    parser.add_argument(
        "--project",
        default=".",
        help="AXVORA project directory to inspect (default: .)",
    )
    parser.add_argument(
        "--bin",
        dest="binary",
        default=None,
        help="path to the axvora CLI (default: auto-detect)",
    )
    parser.add_argument(
        "--timeout",
        type=int,
        default=DEFAULT_TIMEOUT,
        help=f"CLI timeout in seconds (default: {DEFAULT_TIMEOUT})",
    )
    parser.add_argument(
        "--allow-edit",
        action="store_true",
        help="enable guarded editing of axvora.toml (default: read-only)",
    )
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="run built-in rendering and escaping checks, then exit",
    )
    return parser.parse_args(argv)


def main(argv: Sequence[str] | None = None) -> int:
    args = parse_args(argv)
    if args.self_test:
        return run_self_test()
    if args.timeout <= 0:
        print("studio: --timeout must be positive", file=sys.stderr)
        return 2
    if not 0 <= args.port <= 65535:
        print("studio: --port must be between 0 and 65535", file=sys.stderr)
        return 2
    project_dir = Path(args.project).expanduser().resolve()
    if not project_dir.is_dir():
        print(f"studio: project directory not found: {project_dir}", file=sys.stderr)
        return 2
    cli = find_cli(args.binary, project_dir)
    workbench = Workbench(
        project_dir=project_dir,
        cli=cli,
        timeout=args.timeout,
        allow_edit=args.allow_edit,
    )
    try:
        server = make_server(workbench, bind=args.bind, port=args.port)
    except OSError as exc:
        print(f"studio: could not bind {args.bind}:{args.port}: {exc}", file=sys.stderr)
        return 2
    host, port = server.server_address[:2]
    if not is_loopback(args.bind):
        print(
            f"studio: warning: bound to {args.bind}, which is not loopback; "
            "this workbench has no authentication",
            file=sys.stderr,
        )
    print(f"AXVORA Studio workbench: http://{host}:{port}/")
    print(f"  project: {project_dir}")
    print(
        f"  axvora:  {cli if cli is not None else 'not found (pages fall back to documented contracts)'}"
    )
    print(
        "  mode:    guarded editing of axvora.toml enabled"
        if args.allow_edit
        else "  mode:    read-only (pass --allow-edit to edit axvora.toml)"
    )
    print("  press Ctrl+C to stop")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print("\nstudio: stopping")
    finally:
        server.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
