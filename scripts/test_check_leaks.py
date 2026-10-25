"""Behavioral tests for the bounded, read-only leak checker."""

from __future__ import annotations

import contextlib
import io
import json
import sys
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import _check_leaks


class FixtureHandler(BaseHTTPRequestHandler):
    def do_POST(self):
        if self.path != "/api/auth/login":
            self.send_error(404)
            return
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if body == {"username": "falseviewer", "password": "fixture-password"}:
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b"{}")
            return
        if body != {"username": "viewer", "password": "fixture-password"}:
            self.send_error(401)
            return
        self.send_response(200)
        self.send_header("Set-Cookie", "sakka_session=fixture-session; HttpOnly; Path=/")
        self.end_headers()
        self.wfile.write(b"{}")

    def do_GET(self):
        if self.path == "/api/auth/me":
            if "sakka_session=" not in self.headers.get("Cookie", ""):
                self.send_error(401)
                return
            body = b'{"username":"viewer"}'
        elif self.path == "/api/posts":
            body = b'{"title":"private-canary-8451"}'
        elif self.path == "/api/spaces/public":
            body = b'{"name":"public"}'
        elif self.path == "/api/spaces/public/posts":
            body = b'{"title":"private-canary-8451"}' if "sakka_session=" in self.headers.get("Cookie", "") else b"[]"
        elif self.path == "/api/large":
            body = b"x" * 65
        elif self.path == "/api/redirect":
            self.send_response(302)
            self.send_header("Location", "http://example.org/")
            self.end_headers()
            return
        elif self.path == "/api/header-leak":
            self.send_response(302)
            self.send_header("Location", "/landing?token=private-canary-8451")
            self.end_headers()
            return
        elif self.path == "/api/redirect-body-leak":
            self.send_response(302)
            self.send_header("Location", "/landing")
            self.end_headers()
            self.wfile.write(b"private-canary-8451")
            return
        else:
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_args):
        pass


class LeakCheckerTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = ThreadingHTTPServer(("127.0.0.1", 0), FixtureHandler)
        cls.thread = threading.Thread(target=cls.server.serve_forever, daemon=True)
        cls.thread.start()
        cls.base = f"http://127.0.0.1:{cls.server.server_port}"

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()
        cls.thread.join()

    def test_policy_get_routes_are_expanded_and_unresolved_paths_reported(self):
        with tempfile.TemporaryDirectory(dir=Path(__file__).parent) as temporary:
            policy = Path(temporary)
            (policy / "public_routes.rs").write_text('''
                RoutePolicy { method: Method::GET, path: "/posts", auth: Public },
                RoutePolicy { method: Method::POST, path: "/posts", auth: Admin },
                RoutePolicy { method: Method::GET, path: "/spaces/{space}", auth: Public },
                RoutePolicy { method: Method::GET, path: "/spaces/{space}/posts/{slug}", auth: Public },
            ''', encoding="utf-8")
            paths, skipped = _check_leaks.policy_paths(policy, {"space": "public"})
        self.assertEqual(paths, ["/api/posts", "/api/spaces/public"])
        self.assertEqual(skipped, ["/spaces/{space}/posts/{slug}"])

    def test_anonymous_leak_is_reported_without_printing_canary(self):
        manifest = {
            "paths": ["/api/posts", "/api/spaces/public"],
            "markers": [{"id": "private-post", "value": "private-canary-8451", "deny": ["anonymous"]}],
        }
        result = _check_leaks.scan(self.base, manifest, {}, max_bytes=1024)
        self.assertEqual(result["findings"], [{"persona": "anonymous", "path": "/api/posts", "marker": "private-post"}])
        self.assertEqual(result["checked"], 2)
        self.assertNotIn("private-canary-8451", json.dumps(result))

    def test_authenticated_viewer_is_checked_with_its_own_cookie(self):
        manifest = {
            "paths": ["/api/spaces/public/posts"],
            "markers": [{"id": "private-post", "value": "private-canary-8451", "deny": ["anonymous", "viewer"]}],
        }
        result = _check_leaks.scan(self.base, manifest, {"viewer": {"username": "viewer", "password": "fixture-password"}}, max_bytes=1024)
        self.assertEqual(result["findings"], [{"persona": "viewer", "path": "/api/spaces/public/posts", "marker": "private-post"}])
        self.assertEqual(result["checked"], 2)

    def test_truncated_body_and_redirect_are_inconclusive(self):
        manifest = {
            "paths": ["/api/large", "/api/redirect"],
            "markers": [{"id": "private-post", "value": "private-canary-8451", "deny": ["anonymous"],
                         "control": {"persona": "anonymous", "path": "/api/posts"}}],
        }
        result = _check_leaks.scan(self.base, manifest, {}, max_bytes=64)
        self.assertEqual(result["checked"], 0)
        self.assertEqual({entry["reason"] for entry in result["inconclusive"]}, {"body too large", "redirect"})

    def test_redirect_header_exposure_is_reported_without_following_redirect(self):
        result = _check_leaks.scan(self.base, {
            "paths": ["/api/header-leak"],
            "markers": [{"id": "private-post", "value": "private-canary-8451", "deny": ["anonymous"]}],
        }, {}, max_bytes=1024)
        self.assertEqual(result["findings"], [{"persona": "anonymous", "path": "/api/header-leak",
                                               "marker": "private-post"}])
        self.assertEqual(result["inconclusive"][1]["reason"], "redirect")

    def test_redirect_body_exposure_is_reported_without_following_redirect(self):
        result = _check_leaks.scan(self.base, {
            "paths": ["/api/redirect-body-leak"],
            "markers": [{"id": "private-post", "value": "private-canary-8451", "deny": ["anonymous"]}],
        }, {}, max_bytes=1024)
        self.assertEqual(result["findings"], [{"persona": "anonymous", "path": "/api/redirect-body-leak",
                                               "marker": "private-post"}])
        self.assertIn("redirect", {item["reason"] for item in result["inconclusive"]})

    def test_present_positive_control_allows_clean_result(self):
        result = _check_leaks.scan(self.base, {
            "paths": ["/api/spaces/public"],
            "markers": [{"id": "private-post", "value": "private-canary-8451", "deny": ["anonymous"],
                         "control": {"persona": "anonymous", "path": "/api/posts"}}],
        }, {}, max_bytes=1024)
        self.assertEqual(result, {"checked": 1, "findings": [], "inconclusive": []})

    def test_non_loopback_targets_are_refused(self):
        for target in ["http://example.org", "http://127.0.0.1.evil.test", "https://localhost:4444"]:
            with self.subTest(target=target), self.assertRaises(ValueError):
                _check_leaks.validate_base_url(target)

    def test_cli_exit_fails_for_leaks_without_echoing_marker(self):
        with tempfile.TemporaryDirectory(dir=Path(__file__).parent) as temporary:
            root = Path(temporary)
            policy = root / "policy"
            policy.mkdir()
            (policy / "public_routes.rs").write_text('RoutePolicy { method: Method::GET, path: "/posts", auth: Public },', encoding="utf-8")
            manifest = root / "manifest.json"
            manifest.write_text(json.dumps({
                "paths": [], "placeholders": {},
                "markers": [{"id": "secret", "value": "private-canary-8451", "deny": ["anonymous"]}],
            }), encoding="utf-8")
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                code = _check_leaks.main(["--base-url", self.base, "--manifest", str(manifest), "--policy-dir", str(policy)])
        self.assertEqual(code, 1)
        self.assertNotIn("private-canary-8451", output.getvalue())
        self.assertIn('"findings"', output.getvalue())

    def test_missing_positive_control_cannot_report_a_clean_scan(self):
        result = _check_leaks.scan(self.base, {
            "paths": ["/api/spaces/public"],
            "markers": [{"id": "private-post", "value": "private-canary-8451", "deny": ["anonymous"]}],
        }, {}, max_bytes=1024)
        self.assertEqual(result["findings"], [])
        self.assertIn("missing positive control", {item["reason"] for item in result["inconclusive"]})

    def test_login_without_working_session_is_rejected(self):
        manifest = {
            "paths": ["/api/spaces/public"],
            "markers": [{"id": "private-post", "value": "private-canary-8451", "deny": ["viewer"]}],
        }
        with self.assertRaisesRegex(ValueError, "login session invalid for viewer"):
            _check_leaks.scan(self.base, manifest,
                              {"viewer": {"username": "falseviewer", "password": "fixture-password"}},
                              max_bytes=1024)


if __name__ == "__main__":
    unittest.main()
