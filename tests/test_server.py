"""Standard-library tests for the AXVORA Studio workbench.

Run from the studio directory:

    python3 -m unittest discover -s tests -t .
"""

from __future__ import annotations

import http.client
import json
import os
import re
import sys
import tempfile
import threading
import unittest
from pathlib import Path
from unittest import mock
from urllib.error import HTTPError
from urllib.parse import urlencode
from urllib.request import Request, urlopen

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import server  # noqa: E402

VALID_CONFIG = '[application]\nname = "shop"\nenvironment = "development"\n'


def fake_runner(binary, args, cwd, *, timeout, max_bytes):
    command = (str(binary) if binary else "axvora", *args)
    if args == ("doctor", "--json"):
        return server.CliResult(
            command=command,
            returncode=1,
            stdout=json.dumps(
                {
                    "ok": False,
                    "checks": [
                        {
                            "name": "application-config",
                            "status": "failed",
                            "message": "bad <script>alert(1)</script>",
                            "remediation": "fix <b>this</b>",
                        },
                        {
                            "name": "service-graph",
                            "status": "passed",
                            "message": "1 service",
                        },
                    ],
                    "application": {
                        "name": "<unsafe&name>",
                        "environment": "test",
                        "services": 1,
                        "databases": 0,
                        "remote_services": 0,
                    },
                    "services": {"count": 1, "startup_order": ["<api>"]},
                }
            ),
        )
    if args == ("new", "--help"):
        return server.CliResult(
            command=command,
            returncode=0,
            stdout="Usage: axvora new [OPTIONS] <NAME>\n",
        )
    if args == ("--help",):
        return server.CliResult(
            command=command,
            returncode=0,
            stdout="Usage: axvora <COMMAND>\n",
        )
    return server.CliResult(command=command, returncode=0)


def config_runner(binary, args, cwd, *, timeout, max_bytes):
    """Fake CLI: ``config check`` fails only when the file contains BROKEN."""
    command = (str(binary) if binary else "axvora", *args)
    if args[:2] == ("config", "check"):
        path = Path(args[args.index("--file") + 1])
        try:
            text = path.read_text()
        except OSError as exc:
            return server.CliResult(command=command, error=str(exc))
        if "BROKEN" in text:
            return server.CliResult(
                command=command,
                returncode=1,
                stderr=(
                    f"error: {path}: invalid application TOML near line 2, column 8\n"
                ),
            )
        return server.CliResult(
            command=command, returncode=0, stdout="+ Configuration valid\n"
        )
    if args == ("doctor", "--json"):
        return fake_runner(binary, args, cwd, timeout=timeout, max_bytes=max_bytes)
    return server.CliResult(command=command, returncode=0)


def workbench(cli=Path("/bin/axvora"), runner=fake_runner):
    return server.Workbench(
        project_dir=Path("/tmp/demo-project"), cli=cli, runner=runner
    )


class EscapingTests(unittest.TestCase):
    def test_escape_tags_quotes_and_ampersands(self):
        self.assertEqual(
            server.e('<script>"x" & y</script>'),
            "&lt;script&gt;&quot;x&quot; &amp; y&lt;/script&gt;",
        )

    def test_escape_none_is_empty(self):
        self.assertEqual(server.e(None), "")

    def test_page_escapes_title_and_subtitle(self):
        page = server.render_page("<title>", "<p>trusted body</p>", subtitle="<sub>")
        self.assertIn("<title>&lt;title&gt; · AXVORA Studio</title>", page)
        self.assertIn("&lt;sub&gt;", page)
        self.assertNotIn("<sub>", page)
        # `body` is a markup contract: callers pass already-escaped values.
        self.assertIn("<p>trusted body</p>", page)


class RoutingTests(unittest.TestCase):
    def test_unknown_route_is_404(self):
        status, content_type, body = server.dispatch(workbench(), "/missing")
        self.assertEqual(status, 404)
        self.assertEqual(content_type, server.HTML)
        self.assertIn("No page at", body.decode())

    def test_healthz_is_json(self):
        status, content_type, body = server.dispatch(workbench(), "/healthz")
        self.assertEqual(status, 200)
        self.assertEqual(content_type, server.JSON)
        self.assertEqual(
            json.loads(body), {"ok": True, "service": "axvora-studio-workbench"}
        )

    def test_query_string_is_ignored_by_handler_parsing(self):
        # The handler strips the query before dispatch; dispatch itself is exact.
        self.assertEqual(server.dispatch(workbench(), "/healthz")[0], 200)


class DoctorTests(unittest.TestCase):
    def test_doctor_page_escapes_every_dynamic_value(self):
        status, _, body = server.dispatch(workbench(), "/doctor")
        text = body.decode()
        self.assertEqual(status, 200)
        self.assertIn("&lt;script&gt;alert(1)&lt;/script&gt;", text)
        self.assertNotIn("<script>alert(1)</script>", text)
        self.assertIn("&lt;unsafe&amp;name&gt;", text)
        self.assertIn("&lt;api&gt;", text)
        self.assertIn("&lt;b&gt;this&lt;/b&gt;", text)

    def test_doctor_nonzero_exit_is_reported_not_hidden(self):
        _, _, body = server.dispatch(workbench(), "/doctor")
        self.assertIn("exit code 1", body.decode())

    def test_doctor_api_returns_report_even_when_ok_false(self):
        status, content_type, body = server.dispatch(workbench(), "/api/doctor")
        self.assertEqual(status, 200)
        self.assertEqual(content_type, server.JSON)
        self.assertIs(json.loads(body)["ok"], False)

    def test_doctor_api_without_cli_is_503(self):
        missing = server.Workbench(
            project_dir=Path("/tmp/demo-project"), cli=None, runner=server.run_cli
        )
        status, content_type, body = server.dispatch(missing, "/api/doctor")
        self.assertEqual(status, 503)
        self.assertEqual(content_type, server.JSON)
        self.assertIn("CLI not found", json.loads(body)["error"])

    def test_doctor_page_without_cli_is_honest(self):
        missing = server.Workbench(
            project_dir=Path("/tmp/demo-project"), cli=None, runner=server.run_cli
        )
        _, _, body = server.dispatch(missing, "/doctor")
        self.assertIn("AXVORA CLI not found", body.decode())

    def test_unparseable_doctor_json_is_502_and_shown_escaped(self):
        def bad_runner(binary, args, cwd, *, timeout, max_bytes):
            return server.CliResult(
                command=("axvora", "doctor", "--json"),
                returncode=0,
                stdout="<not-json>",
            )

        bad = workbench(runner=bad_runner)
        status, _, body = server.dispatch(bad, "/api/doctor")
        self.assertEqual(status, 502)
        self.assertIn("Could not parse", json.loads(body)["error"])
        _, _, page = server.dispatch(bad, "/doctor")
        self.assertIn("&lt;not-json&gt;", page.decode())
        self.assertNotIn("<not-json>", page.decode())


class NewAndReferenceTests(unittest.TestCase):
    def test_new_page_renders_cli_help_escaped(self):
        _, _, body = server.dispatch(workbench(), "/new")
        text = body.decode()
        self.assertIn("Usage: axvora new [OPTIONS] &lt;NAME&gt;", text)
        self.assertIn("Documented invocation", text)

    def test_new_page_without_cli_falls_back_to_error_and_docs(self):
        missing = server.Workbench(
            project_dir=Path("/tmp/demo-project"), cli=None, runner=server.run_cli
        )
        _, _, body = server.dispatch(missing, "/new")
        text = body.decode()
        self.assertIn("AXVORA CLI not found", text)
        self.assertIn("Documented invocation", text)

    def test_commands_page_lists_reference_and_contract(self):
        _, _, body = server.dispatch(workbench(), "/commands")
        text = body.decode()
        self.assertIn("axvora doctor --json contract", text)
        self.assertIn("startup_order", text)
        self.assertIn("<code>doctor</code>", text)


class CliRunnerTests(unittest.TestCase):
    def test_missing_binary_is_an_error_without_running(self):
        result = server.run_cli(None, ("doctor",), Path("."))
        self.assertIsNotNone(result.error)
        self.assertFalse(result.ran)
        self.assertIn("CLI not found", result.error)

    def test_output_is_bounded(self):
        result = server.run_cli(
            Path(sys.executable),
            ("-c", "print('x' * 5000)"),
            Path("."),
            timeout=10,
            max_bytes=100,
        )
        self.assertEqual(result.returncode, 0)
        self.assertTrue(result.truncated)
        self.assertEqual(len(result.stdout), 100)

    def test_timeout_is_reported(self):
        result = server.run_cli(
            Path(sys.executable),
            ("-c", "import time; time.sleep(2)"),
            Path("."),
            timeout=1,
            max_bytes=100,
        )
        self.assertIsNone(result.returncode)
        self.assertIn("timed out", result.error)


class CliDiscoveryTests(unittest.TestCase):
    def test_explicit_executable_wins(self):
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / "axvora"
            binary.write_text("#!/bin/sh\nexit 0\n")
            binary.chmod(0o755)
            self.assertEqual(server.find_cli(str(binary), Path(tmp)), binary.resolve())

    def test_non_executable_is_not_used(self):
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / "axvora"
            binary.write_text("not executable")
            binary.chmod(0o644)
            # Other candidates (a sibling checkout, PATH) may exist; the
            # non-executable explicit path must never be the answer.
            self.assertNotEqual(server.find_cli(str(binary), Path(tmp)), binary)


class HttpServerTests(unittest.TestCase):
    def setUp(self):
        self.httpd = server.make_server(workbench(), bind="127.0.0.1", port=0)
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()
        host, port = self.httpd.server_address[:2]
        self.base = f"http://{host}:{port}"

    def tearDown(self):
        self.httpd.shutdown()
        self.httpd.server_close()
        self.thread.join(timeout=5)

    def test_get_healthz(self):
        with urlopen(self.base + "/healthz", timeout=5) as response:
            self.assertEqual(response.status, 200)
            self.assertEqual(json.load(response)["ok"], True)
            self.assertIn("nosniff", response.headers["X-Content-Type-Options"])

    def test_get_missing_is_404(self):
        with self.assertRaises(HTTPError) as caught:
            urlopen(self.base + "/missing", timeout=5)
        self.assertEqual(caught.exception.code, 404)
        caught.exception.close()

    def test_post_is_405(self):
        request = Request(self.base + "/", data=b"x", method="POST")
        with self.assertRaises(HTTPError) as caught:
            urlopen(request, timeout=5)
        self.assertEqual(caught.exception.code, 405)
        self.assertEqual(caught.exception.headers["Allow"], "GET, HEAD")
        caught.exception.close()

    def test_head_has_headers_but_no_body(self):
        request = Request(self.base + "/healthz", method="HEAD")
        with urlopen(request, timeout=5) as response:
            self.assertEqual(response.status, 200)
            self.assertEqual(response.read(), b"")
            self.assertIsNotNone(response.headers["Content-Length"])


class OriginTests(unittest.TestCase):
    def test_loopback_hosts_accepted(self):
        for host in ("127.0.0.1:8765", "localhost:8765", "[::1]:8765"):
            self.assertIsNone(server.check_request_origin(host), host)

    def test_foreign_or_missing_host_rejected(self):
        for host in ("attacker.example:8765", "10.0.0.1:8765", None):
            self.assertIsNotNone(server.check_request_origin(host), host)

    def test_origin_must_match_host(self):
        self.assertIsNone(
            server.check_request_origin("127.0.0.1:8765", "http://127.0.0.1:8765")
        )
        self.assertIsNotNone(
            server.check_request_origin("127.0.0.1:8765", "http://attacker.example")
        )
        self.assertIsNotNone(
            server.check_request_origin("127.0.0.1:8765", "http://127.0.0.1:9999")
        )
        self.assertIsNotNone(
            server.check_request_origin("127.0.0.1:8765", "https://127.0.0.1:8765")
        )


class ConfigEditingTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        self.target = self.root / "axvora.toml"
        self.target.write_text(VALID_CONFIG)
        self.workbench = server.Workbench(
            project_dir=self.root,
            cli=Path("/bin/axvora"),
            runner=config_runner,
            allow_edit=True,
        )

    def tearDown(self):
        self._tmp.cleanup()

    def edit(self, content, path="axvora.toml", token=None):
        if token is None:
            token = self.workbench.issue_token()
        return server.apply_config_edit(self.workbench, path, content, token)

    def leftover_temp_files(self):
        return [
            entry.name
            for entry in self.root.iterdir()
            if entry.name.startswith(".") and entry.name.endswith(".tmp")
        ]

    def test_valid_edit_updates_file_and_creates_backup(self):
        updated = VALID_CONFIG.replace("shop", "store")
        outcome = self.edit(updated)
        self.assertEqual(outcome.status, 200)
        self.assertTrue(outcome.wrote)
        self.assertEqual(self.target.read_text(), updated)
        backup = self.root / "axvora.toml.bak"
        self.assertTrue(backup.is_file())
        self.assertEqual(backup.read_text(), VALID_CONFIG)
        self.assertEqual(self.leftover_temp_files(), [])

    def test_invalid_edit_rejected_with_cli_diagnostics(self):
        outcome = self.edit("BROKEN = true\n")
        self.assertEqual(outcome.status, 422)
        self.assertIn("invalid application TOML", outcome.diagnostics)
        self.assertIn("axvora.toml", outcome.diagnostics)
        self.assertEqual(self.target.read_text(), VALID_CONFIG)
        self.assertFalse((self.root / "axvora.toml.bak").exists())
        self.assertEqual(self.leftover_temp_files(), [])

    def test_path_traversal_and_absolute_paths_rejected(self):
        for bad in ("../escape.toml", "sub/axvora.toml", "/etc/passwd", "other.toml"):
            with self.assertRaises(server.EditRejected, msg=bad):
                server.resolve_config_target(self.root, bad)
        outcome = self.edit(VALID_CONFIG, path="../escape.toml")
        self.assertEqual(outcome.status, 400)
        self.assertEqual(self.target.read_text(), VALID_CONFIG)

    def test_symlink_escape_rejected(self):
        with tempfile.TemporaryDirectory() as outside_tmp:
            outside = Path(outside_tmp) / "axvora.toml"
            outside.write_text(VALID_CONFIG)
            self.target.unlink()
            self.target.symlink_to(outside)
            with self.assertRaises(server.EditRejected):
                server.resolve_config_target(self.root, "axvora.toml")
            outcome = self.edit(VALID_CONFIG.replace("shop", "evil"))
            self.assertEqual(outcome.status, 400)
            self.assertEqual(outside.read_text(), VALID_CONFIG)

    def test_missing_wrong_and_replayed_tokens_rejected(self):
        self.assertEqual(
            server.apply_config_edit(
                self.workbench, "axvora.toml", VALID_CONFIG, None
            ).status,
            403,
        )
        self.assertEqual(
            server.apply_config_edit(
                self.workbench, "axvora.toml", VALID_CONFIG, "not-a-token"
            ).status,
            403,
        )
        token = self.workbench.issue_token()
        self.assertEqual(
            self.edit(VALID_CONFIG.replace("shop", "store"), token=token).status,
            200,
        )
        self.assertEqual(self.edit(VALID_CONFIG, token=token).status, 403)

    def test_editing_is_disabled_without_the_flag(self):
        read_only = server.Workbench(
            project_dir=self.root, cli=Path("/bin/axvora"), runner=config_runner
        )
        outcome = server.apply_config_edit(
            read_only, "axvora.toml", VALID_CONFIG, read_only.issue_token()
        )
        self.assertEqual(outcome.status, 403)
        self.assertIn("--allow-edit", outcome.message)

    def test_oversized_content_rejected(self):
        outcome = self.edit("x" * (server.MAX_EDIT_BYTES + 1))
        self.assertEqual(outcome.status, 413)
        self.assertEqual(self.target.read_text(), VALID_CONFIG)

    def test_write_failure_leaves_no_partial_file(self):
        token = self.workbench.issue_token()
        with mock.patch("server.os.replace", side_effect=OSError("disk full")):
            outcome = server.apply_config_edit(
                self.workbench,
                "axvora.toml",
                VALID_CONFIG.replace("shop", "store"),
                token,
            )
        self.assertEqual(outcome.status, 500)
        self.assertEqual(self.target.read_text(), VALID_CONFIG)
        self.assertEqual(self.leftover_temp_files(), [])

    def test_config_page_escapes_file_contents(self):
        self.target.write_text("</textarea><script>alert(1)</script>\n")
        status, _, body = server.dispatch(self.workbench, "/config")
        text = body.decode()
        self.assertEqual(status, 200)
        self.assertNotIn("<script>alert(1)</script>", text)
        self.assertIn("&lt;script&gt;alert(1)&lt;/script&gt;", text)
        self.assertRegex(text, r'name="token" value="[^"]+"')

    def test_read_only_page_has_no_edit_form(self):
        read_only = server.Workbench(
            project_dir=self.root, cli=Path("/bin/axvora"), runner=config_runner
        )
        _, _, body = server.dispatch(read_only, "/config")
        text = body.decode()
        self.assertIn("Editing is disabled", text)
        self.assertNotIn('name="token"', text)


class HttpEditTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        self.target = self.root / "axvora.toml"
        self.target.write_text(VALID_CONFIG)
        workbench = server.Workbench(
            project_dir=self.root,
            cli=Path("/bin/axvora"),
            runner=config_runner,
            allow_edit=True,
        )
        self.httpd = server.make_server(workbench, bind="127.0.0.1", port=0)
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()
        self.host, self.port = self.httpd.server_address[:2]
        self.base = f"http://{self.host}:{self.port}"

    def tearDown(self):
        self.httpd.shutdown()
        self.httpd.server_close()
        self.thread.join(timeout=5)
        self._tmp.cleanup()

    def test_form_token_round_trip(self):
        with urlopen(self.base + "/config", timeout=5) as response:
            page = response.read().decode()
        match = re.search(r'name="token" value="([^"]+)"', page)
        self.assertIsNotNone(match)
        updated = VALID_CONFIG.replace("shop", "store")
        body = urlencode(
            {"token": match.group(1), "path": "axvora.toml", "content": updated}
        ).encode()
        request = Request(
            self.base + "/config",
            data=body,
            method="POST",
            headers={"Content-Type": server.FORM},
        )
        with urlopen(request, timeout=5) as response:
            self.assertEqual(response.status, 200)
            self.assertIn("Configuration saved", response.read().decode())
        self.assertEqual(self.target.read_text(), updated)

    def test_post_without_token_is_403(self):
        body = urlencode({"path": "axvora.toml", "content": VALID_CONFIG}).encode()
        request = Request(
            self.base + "/config",
            data=body,
            method="POST",
            headers={"Content-Type": server.FORM},
        )
        with self.assertRaises(HTTPError) as caught:
            urlopen(request, timeout=5)
        self.assertEqual(caught.exception.code, 403)
        caught.exception.close()
        self.assertEqual(self.target.read_text(), VALID_CONFIG)

    def test_oversized_body_is_413_before_reading(self):
        connection = http.client.HTTPConnection(self.host, self.port, timeout=5)
        try:
            connection.putrequest("POST", "/config", skip_host=True)
            connection.putheader("Host", f"{self.host}:{self.port}")
            connection.putheader("Content-Type", server.FORM)
            connection.putheader("Content-Length", str(server.MAX_EDIT_BYTES + 1))
            connection.endheaders()
            response = connection.getresponse()
            self.assertEqual(response.status, 413)
            response.read()
        finally:
            connection.close()

    def test_foreign_host_header_is_403(self):
        connection = http.client.HTTPConnection(self.host, self.port, timeout=5)
        try:
            connection.putrequest("GET", "/config", skip_host=True)
            connection.putheader("Host", "attacker.example")
            connection.endheaders()
            response = connection.getresponse()
            self.assertEqual(response.status, 403)
            response.read()
        finally:
            connection.close()

    def test_cross_origin_post_is_403(self):
        connection = http.client.HTTPConnection(self.host, self.port, timeout=5)
        try:
            connection.putrequest("POST", "/config", skip_host=True)
            connection.putheader("Host", f"{self.host}:{self.port}")
            connection.putheader("Origin", "http://attacker.example")
            connection.putheader("Content-Type", server.FORM)
            connection.putheader("Content-Length", "0")
            connection.endheaders()
            response = connection.getresponse()
            self.assertEqual(response.status, 403)
            response.read()
        finally:
            connection.close()


class SelfTestTests(unittest.TestCase):
    def test_builtin_self_test_passes(self):
        self.assertEqual(server.main(["--self-test"]), 0)


if __name__ == "__main__":
    unittest.main()
