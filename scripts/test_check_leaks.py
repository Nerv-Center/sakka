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
    once_requests = 0

    def persona(self):
        cookie = self.headers.get("Cookie", "")
        return cookie.partition("sakka_session=")[2].partition(";")[0]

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
        username = body.get("username")
        if (body != {"username": username, "password": "fixture-password"}
                or username not in {"viewer", "admin", "alice", "bob"}):
            self.send_error(401)
            return
        self.send_response(200)
        self.send_header("Set-Cookie", f"sakka_session={username}; HttpOnly; Path=/")
        self.end_headers()
        self.wfile.write(b"{}")

    def do_GET(self):
        if self.path == "/api/auth/me":
            persona = self.persona()
            if not persona:
                self.send_error(401)
                return
            role = "admin" if persona == "admin" else "user"
            body = json.dumps({"username": persona, "role": role}).encode()
        elif self.path == "/api/admin/stats":
            if self.persona() != "admin":
                self.send_error(403 if self.persona() else 401)
                return
            body = b'{"count":1}'
        elif self.path == "/api/admin/leaky":
            body = b'{"token":"admin-private-canary-9317"}'
        elif self.path == "/api/admin/empty-open":
            body = b"{}"
        elif self.path == "/api/admin/once":
            type(self).once_requests += 1
            if self.once_requests > 1:
                self.send_error(403)
                return
            body = b'{"token":"admin-private-canary-9317"}'
        elif self.path == "/api/users/alice/private":
            if self.persona() not in {"alice", "bob", "admin"}:
                self.send_error(401)
                return
            body = b'{"note":"alice-private-canary-7192"}'
        elif self.path == "/api/users/bob/private":
            if self.persona() not in {"bob", "admin"}:
                self.send_error(403 if self.persona() else 401)
                return
            body = b'{"note":"bob-private-canary-2364"}'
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

    def test_policy_access_derives_auth_and_admin_expectations(self):
        with tempfile.TemporaryDirectory(dir=Path(__file__).parent) as temporary:
            root = Path(temporary)
            policy = root / "policy"
            policy.mkdir()
            (policy / "protected_routes.rs").write_text('''
                RoutePolicy { method: Method::GET, path: "/auth/me", auth: Auth },
                RoutePolicy { method: Method::GET, path: "/admin/stats", auth: Admin },
                RoutePolicy { method: Method::POST, path: "/admin/stats", auth: Admin },
                RoutePolicy { method: Method::GET, path: "/admin/audit/{id}", auth: Admin },
                RoutePolicy { method: Method::GET, path: "/posts", auth: Public },
            ''', encoding="utf-8")
            manifest = root / "manifest.json"
            manifest.write_text(json.dumps({"policy_access": True}), encoding="utf-8")
            admin = root / "admin.json"
            admin.write_text(json.dumps({"username": "admin", "password": "fixture-password", "role": "admin"}))
            viewer = root / "viewer.json"
            viewer.write_text(json.dumps({"username": "viewer", "password": "fixture-password", "role": "user"}))
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                code = _check_leaks.main(["--base-url", self.base, "--manifest", str(manifest),
                                          "--policy-dir", str(policy), "--credential", f"admin={admin}",
                                          "--credential", f"viewer={viewer}"])
        result = json.loads(output.getvalue())
        self.assertNotIn("error", result, result)
        self.assertEqual(code, 2)
        self.assertEqual(result["access_checked"], 6)
        self.assertEqual(result["findings"], [])
        self.assertEqual(result["routes_skipped"], ["/admin/audit/{id}"])

    def test_policy_access_requires_verified_roles(self):
        with tempfile.TemporaryDirectory(dir=Path(__file__).parent) as temporary:
            policy = Path(temporary)
            (policy / "protected_routes.rs").write_text(
                'RoutePolicy { method: Method::GET, path: "/admin/stats", auth: Admin },',
                encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "roles"):
                _check_leaks.policy_access_cases(policy, {}, {"viewer": {"username": "viewer"}})

    def test_policy_access_flags_unexpected_admin_success(self):
        with tempfile.TemporaryDirectory(dir=Path(__file__).parent) as temporary:
            root = Path(temporary)
            policy = root / "policy"
            policy.mkdir()
            (policy / "protected_routes.rs").write_text(
                'RoutePolicy { method: Method::GET, path: "/admin/empty-open", auth: Admin },',
                encoding="utf-8")
            manifest = root / "manifest.json"
            manifest.write_text(json.dumps({"policy_access": True}))
            admin = root / "admin.json"
            admin.write_text(json.dumps({"username": "admin", "password": "fixture-password", "role": "admin"}))
            viewer = root / "viewer.json"
            viewer.write_text(json.dumps({"username": "viewer", "password": "fixture-password", "role": "user"}))
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                code = _check_leaks.main(["--base-url", self.base, "--manifest", str(manifest),
                                          "--policy-dir", str(policy), "--credential", f"admin={admin}",
                                          "--credential", f"viewer={viewer}"])
        result = json.loads(output.getvalue())
        self.assertEqual(code, 1)
        self.assertEqual(result["unexpected_access_by_persona"], {"anonymous": 1, "viewer": 1})
        self.assertEqual({item["kind"] for item in result["findings"]}, {"unexpected_access"})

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
        self.assertEqual(result, {"checked": 1, "access_checked": 0, "findings": [],
                                  "unexpected_access_by_persona": {}, "inconclusive": []})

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

    def test_access_matrix_checks_anonymous_user_and_admin_statuses(self):
        result = _check_leaks.scan(self.base, {
            "access": [{"id": "admin-stats", "path": "/api/admin/stats",
                        "expect": {"anonymous": "deny", "viewer": "deny", "admin": "allow"}}],
        }, {
            "viewer": {"username": "viewer", "password": "fixture-password", "role": "user"},
            "admin": {"username": "admin", "password": "fixture-password", "role": "admin"},
        }, max_bytes=1024)
        self.assertEqual(result["access_checked"], 3)
        self.assertEqual(result["findings"], [])
        self.assertEqual(result["inconclusive"], [])

    def test_unexpected_admin_access_is_reported_separately_from_data_leak(self):
        result = _check_leaks.scan(self.base, {
            "access": [{"id": "admin-only", "path": "/api/admin/leaky",
                        "expect": {"anonymous": "deny", "viewer": "deny", "admin": "allow"}}],
            "markers": [{"id": "admin-token", "value": "admin-private-canary-9317",
                         "deny": ["anonymous", "viewer"],
                         "control": {"persona": "admin", "path": "/api/admin/leaky"}}],
        }, {
            "viewer": {"username": "viewer", "password": "fixture-password"},
            "admin": {"username": "admin", "password": "fixture-password"},
        }, max_bytes=1024)
        self.assertEqual(result["access_checked"], 3)
        self.assertEqual(result["unexpected_access_by_persona"], {"anonymous": 1, "viewer": 1})
        self.assertEqual(len([finding for finding in result["findings"] if finding.get("kind") == "unexpected_access"]), 2)
        self.assertEqual(len([finding for finding in result["findings"] if finding.get("marker") == "admin-token"]), 2)
        self.assertNotIn("admin-private-canary-9317", json.dumps(result))

    def test_successful_status_without_canary_is_an_access_finding(self):
        result = _check_leaks.scan(self.base, {
            "access": [{"id": "admin-empty", "path": "/api/admin/empty-open",
                        "expect": {"anonymous": "deny", "admin": "allow"}}],
        }, {"admin": {"username": "admin", "password": "fixture-password"}}, max_bytes=1024)
        self.assertEqual(result["findings"], [{"kind": "unexpected_access", "case": "admin-empty",
                                               "persona": "anonymous", "path": "/api/admin/empty-open",
                                               "status": 200}])
        self.assertEqual(result["unexpected_access_by_persona"], {"anonymous": 1})

    def test_marker_and_access_status_use_the_same_response(self):
        FixtureHandler.once_requests = 0
        result = _check_leaks.scan(self.base, {
            "access": [{"id": "admin-once", "path": "/api/admin/once",
                        "expect": {"anonymous": "deny", "admin": "allow"}}],
            "markers": [{"id": "admin-token", "value": "admin-private-canary-9317",
                         "deny": ["anonymous"],
                         "control": {"persona": "admin", "path": "/api/admin/leaky"}}],
        }, {"admin": {"username": "admin", "password": "fixture-password"}}, max_bytes=1024)
        self.assertEqual(FixtureHandler.once_requests, 2)
        self.assertEqual(len(result["findings"]), 2)

    def test_access_case_without_allowed_persona_is_incomplete(self):
        result = _check_leaks.scan(self.base, {
            "access": [{"id": "admin-stats", "path": "/api/admin/stats",
                        "expect": {"anonymous": "deny"}}],
        }, {}, max_bytes=1024)
        self.assertIn("missing positive access control",
                      {item["reason"] for item in result["inconclusive"]})

    def test_cross_user_private_marker_is_reported_and_owner_control_passes(self):
        result = _check_leaks.scan(self.base, {
            "paths": ["/api/users/alice/private", "/api/users/bob/private"],
            "markers": [
                {"id": "alice-note", "value": "alice-private-canary-7192", "deny": ["bob", "anonymous"],
                 "control": {"persona": "alice", "path": "/api/users/alice/private"}},
                {"id": "bob-note", "value": "bob-private-canary-2364", "deny": ["alice", "anonymous"],
                 "control": {"persona": "bob", "path": "/api/users/bob/private"}},
            ],
        }, {
            "alice": {"username": "alice", "password": "fixture-password"},
            "bob": {"username": "bob", "password": "fixture-password"},
        }, max_bytes=1024)
        self.assertEqual(result["findings"], [{"persona": "bob", "path": "/api/users/alice/private", "marker": "alice-note"}])
        self.assertEqual(result["inconclusive"], [])

    def test_admin_can_be_a_denied_persona_for_owner_only_data(self):
        result = _check_leaks.scan(self.base, {
            "paths": ["/api/users/alice/private"],
            "markers": [{"id": "alice-note", "value": "alice-private-canary-7192",
                         "deny": ["admin"],
                         "control": {"persona": "alice", "path": "/api/users/alice/private"}}],
        }, {
            "alice": {"username": "alice", "password": "fixture-password", "role": "user"},
            "admin": {"username": "admin", "password": "fixture-password", "role": "admin"},
        }, max_bytes=1024)
        self.assertEqual(result["findings"], [{"persona": "admin", "path": "/api/users/alice/private",
                                               "marker": "alice-note"}])
        self.assertEqual(result["inconclusive"], [])

    def test_declared_role_must_match_authenticated_session(self):
        with self.assertRaisesRegex(ValueError, "login role invalid for viewer"):
            _check_leaks.scan(self.base, {
                "access": [{"id": "admin-stats", "path": "/api/admin/stats",
                            "expect": {"viewer": "deny"}}],
            }, {"viewer": {"username": "viewer", "password": "fixture-password", "role": "admin"}},
                max_bytes=1024)

    def test_invalid_access_expectations_are_rejected(self):
        for expect in ({"viewer": "maybe"}, {"missing": "deny"}):
            with self.subTest(expect=expect), self.assertRaises(ValueError):
                _check_leaks.scan(self.base, {
                    "access": [{"id": "admin-stats", "path": "/api/admin/stats", "expect": expect}],
                }, {"viewer": {"username": "viewer", "password": "fixture-password"}},
                    max_bytes=1024)


if __name__ == "__main__":
    unittest.main()
