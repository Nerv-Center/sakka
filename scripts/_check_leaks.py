#!/usr/bin/env python3
"""Read-only confidentiality sweep against a disposable loopback Sakka server.

Run inside WSL. A manifest supplies non-public canaries and path parameters;
credentials are read from separate JSON files, never printed. The checker
enumerates GET routes from Sakka's policy files and supplements them with
manifest paths for query variants. A clean run means only that these markers
were absent from the exercised responses, not that the service has no leaks.

Manifest shape (canary values must be seeded in the disposable target):
  {"placeholders": {"space": "private", "category": "general", "slug": "locked"},
   "policy_access": true,
   "paths": ["/api/posts?space=private"],
   "access": [{"id": "admin-stats", "path": "/api/admin/stats",
               "expect": {"anonymous": "deny", "viewer": "deny", "admin": "allow"}}],
   "markers": [{"id": "private-title", "value": "UNIQUE-ASCII-CANARY",
                "deny": ["anonymous", "viewer"],
                "control": {"persona": "admin",
                            "path": "/api/spaces/private/general/posts/locked"}}]}

Access expectations require HTTP 2xx for "allow" and 401, 403, or 404 for
"deny". An unexpected 2xx is an access finding; a canary finding proves data
exposure. Each access case needs an allowed persona as a positive control.
Policy access checks derive Auth and Admin GET expectations from route policy;
handler-specific restrictions may leave an allowed control inconclusive.
Credential files contain username, password, and optionally the expected role
from /api/auth/me. Use distinct accounts for cross-user checks; a marker's
deny list may name any persona, including an admin that should not see it.
Policy access requires declared user/admin roles in every credential file.

Example inside WSL, with Sakka already running on a disposable copy:
  python3 scripts/_check_leaks.py --base-url http://127.0.0.1:4444 \
    --manifest /tmp/leak-manifest.json \
    --credential admin=/tmp/admin-credentials.json \
    --credential viewer=/tmp/viewer-credentials.json

Exit 0: no findings and complete coverage; 1: data or access finding;
2: invalid input or incomplete coverage. Never point it at a live remote host.
"""

from __future__ import annotations

import argparse
import http.cookiejar
import ipaddress
import json
import re
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path


DEFAULT_POLICY = Path(__file__).resolve().parents[1] / "engine/src/api/policy"
MAX_RESPONSE_BYTES = 2 * 1024 * 1024
GET_ROUTE = re.compile(r'RoutePolicy\s*\{\s*method:\s*Method::GET,\s*path:\s*"([^"]+)"', re.S)
GET_ACCESS_ROUTE = re.compile(
    r'RoutePolicy\s*\{\s*method:\s*Method::GET,\s*path:\s*"([^"]+)",\s*auth:\s*(Auth|Admin)\b', re.S)
PARAMETER = re.compile(r"\{(\*?[a-z_]+)\}")


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, file, code, message, headers, newurl):
        return None


def validate_base_url(value: str) -> str:
    parsed = urllib.parse.urlsplit(value)
    try:
        host = ipaddress.ip_address(parsed.hostname or "")
        port = parsed.port
    except ValueError as error:
        raise ValueError("base URL must use a numeric loopback host and port") from error
    if (parsed.scheme != "http" or not host.is_loopback or port is None
            or parsed.username or parsed.password or parsed.query or parsed.fragment
            or parsed.path not in ("", "/")):
        raise ValueError("base URL must be an HTTP loopback origin with no path or credentials")
    return value.rstrip("/")


def _expand_path(pattern: str, placeholders: dict[str, str]) -> str | None:
    missing = False

    def replace(match: re.Match[str]) -> str:
        nonlocal missing
        key = match.group(1)
        value = placeholders.get(key)
        if value is None or value == "":
            missing = True
            return match.group(0)
        return urllib.parse.quote(value, safe="/" if key.startswith("*") else "")

    path = PARAMETER.sub(replace, pattern)
    return None if missing else "/api" + path


def policy_paths(directory: Path, placeholders: dict[str, str]) -> tuple[list[str], list[str]]:
    patterns: set[str] = set()
    for source in sorted(directory.glob("*_routes.rs")):
        patterns.update(GET_ROUTE.findall(source.read_text(encoding="utf-8")))
    if not patterns:
        raise ValueError("no GET routes found in policy directory")
    paths: list[str] = []
    skipped: list[str] = []
    for pattern in sorted(patterns):
        path = _expand_path(pattern, placeholders)
        if path is None:
            skipped.append(pattern)
        else:
            paths.append(path)
    return paths, skipped


def policy_access_cases(directory: Path, placeholders: dict[str, str],
                        credentials: dict[str, dict[str, str]]) -> list[dict]:
    if not credentials or any(login.get("role") not in ("user", "admin")
                              for login in credentials.values()):
        raise ValueError("policy access requires declared user/admin roles for all credentials")
    rules: set[tuple[str, str]] = set()
    for source in sorted(directory.glob("*_routes.rs")):
        rules.update(GET_ACCESS_ROUTE.findall(source.read_text(encoding="utf-8")))
    if any(auth == "Admin" for _, auth in rules) and not any(
            login["role"] == "admin" for login in credentials.values()):
        raise ValueError("policy access requires a verified admin role")
    cases = []
    for pattern, auth in sorted(rules):
        path = _expand_path(pattern, placeholders)
        if path is None:
            continue
        expect = {"anonymous": "deny"}
        for name, login in credentials.items():
            expect[name] = "allow" if auth == "Auth" or login["role"] == "admin" else "deny"
        cases.append({"id": f"policy:{auth}:{pattern}", "path": path, "expect": expect})
    return cases


def _opener() -> urllib.request.OpenerDirector:
    return urllib.request.build_opener(
        urllib.request.ProxyHandler({}),
        urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()),
        NoRedirect(),
    )


def _request(opener: urllib.request.OpenerDirector, url: str, *, body: bytes | None = None,
             max_bytes: int) -> tuple[int, bytes, str | None, bytes]:
    headers = {"Accept": "application/json"}
    if body is not None:
        headers["Content-Type"] = "application/json"
    request = urllib.request.Request(url, data=body, headers=headers)
    try:
        response = opener.open(request, timeout=10)
    except urllib.error.HTTPError as error:
        response = error
    with response:
        status = response.status
        headers = b"\n".join(
            f"{name}: {value}".encode("utf-8", errors="replace")
            for name, value in response.headers.items()
        )
        content = response.read(max_bytes + 1)
    if len(content) > max_bytes:
        return status, content, "body too large", headers
    if 300 <= status < 400:
        return status, content, "redirect", headers
    if status >= 500:
        return status, content, "server error", headers
    return status, content, None, headers


def _safe_path(path: str) -> str:
    parsed = urllib.parse.urlsplit(path)
    if (not path.startswith("/api/") or path.startswith("//") or parsed.scheme
            or parsed.netloc or parsed.fragment or "\\" in path):
        raise ValueError("probe path must be a relative /api/ path")
    return path


def scan(base_url: str, manifest: dict, credentials: dict[str, dict[str, str]],
         *, max_bytes: int = MAX_RESPONSE_BYTES) -> dict:
    base = validate_base_url(base_url)
    if max_bytes < 1:
        raise ValueError("max_bytes must be positive")
    markers = manifest.get("markers", [])
    access = manifest.get("access", [])
    if not markers and not access:
        raise ValueError("manifest must contain markers or access cases")
    if (not isinstance(markers, list) or any(not isinstance(marker, dict) or not marker.get("id")
            or not marker.get("value") or not marker.get("deny") for marker in markers)):
        raise ValueError("markers must be named and have values and denied personas")
    if (not isinstance(access, list) or any(not isinstance(case, dict) or not case.get("id")
            or not case.get("path") or not isinstance(case.get("expect"), dict)
            or not case["expect"] or any(value not in ("allow", "deny")
                                        for value in case["expect"].values()) for case in access)):
        raise ValueError("access cases need an id, path, and allow/deny expectations")
    if len({case["id"] for case in access}) != len(access):
        raise ValueError("access case ids must be unique")
    access_paths = [_safe_path(case["path"]) for case in access]
    paths = list(dict.fromkeys(_safe_path(path) for path in manifest.get("paths", []))) if markers else []
    if markers and not paths and not access:
        raise ValueError("no paths to check")
    if markers:
        paths = list(dict.fromkeys(paths + access_paths))

    openers = {"anonymous": _opener()}
    for name, login in credentials.items():
        if name == "anonymous" or not name or not login.get("username") or not login.get("password"):
            raise ValueError("invalid credential entry")
        opener = _opener()
        payload = json.dumps({"username": login["username"],
                              "password": login["password"]}).encode("utf-8")
        try:
            status, _body, reason, _headers = _request(
                opener, base + "/api/auth/login", body=payload, max_bytes=max_bytes)
        except urllib.error.URLError as error:
            raise ValueError(f"login transport failed for {name}") from error
        if status != 200 or reason:
            raise ValueError(f"login failed for {name}: HTTP {status}")
        try:
            me_status, me_body, me_reason, _headers = _request(
                opener, base + "/api/auth/me", max_bytes=max_bytes)
            identity = json.loads(me_body) if not me_reason else {}
        except (urllib.error.URLError, json.JSONDecodeError) as error:
            raise ValueError(f"login session invalid for {name}") from error
        if me_status != 200 or identity.get("username") != login["username"]:
            raise ValueError(f"login session invalid for {name}")
        if login.get("role") and identity.get("role") != login["role"]:
            raise ValueError(f"login role invalid for {name}")
        openers[name] = opener

    required = ({name for marker in markers for name in marker["deny"]}
                | {name for case in access for name in case["expect"]})
    unknown = sorted(required - openers.keys())
    if unknown:
        raise ValueError(f"missing credentials for personas: {', '.join(unknown)}")

    result: dict = {"checked": 0, "access_checked": 0, "findings": [],
                    "unexpected_access_by_persona": {}, "inconclusive": []}
    for marker in markers:
        control = marker.get("control")
        if not control:
            result["inconclusive"].append({"marker": marker["id"],
                                           "reason": "missing positive control"})
            continue
        name = control.get("persona")
        if name not in openers:
            raise ValueError(f"positive control persona unavailable for {marker['id']}")
        path = _safe_path(control.get("path", ""))
        try:
            status, body, reason, headers = _request(openers[name], base + path, max_bytes=max_bytes)
        except (urllib.error.URLError, TimeoutError, OSError):
            status, body, reason, headers = 0, b"", "transport failure", b""
        if reason or status != 200 or marker["value"].encode("utf-8") not in body + headers:
            result["inconclusive"].append({"marker": marker["id"], "path": path,
                                           "reason": "positive control absent"})
    access_targets: dict[tuple[str, str], list[tuple[dict, str]]] = {}
    for case, path in zip(access, access_paths):
        if "allow" not in case["expect"].values():
            result["inconclusive"].append({"case": case["id"],
                                           "reason": "missing positive access control"})
        for name, expected in case["expect"].items():
            access_targets.setdefault((name, path), []).append((case, expected))
    marker_paths = set(paths)
    for name, opener in openers.items():
        relevant = [marker for marker in markers if name in marker["deny"]]
        targets = list(dict.fromkeys((paths if relevant else []) + [
            path for persona, path in access_targets if persona == name]))
        for path in targets:
            try:
                status, body, reason, headers = _request(opener, base + path, max_bytes=max_bytes)
            except (urllib.error.URLError, TimeoutError, OSError):
                status, body, reason, headers = 0, b"", "transport failure", b""
            if relevant and path in marker_paths:
                for marker in relevant:
                    if marker["value"].encode("utf-8") in body + headers:
                        result["findings"].append({"persona": name, "path": path,
                                                   "marker": marker["id"]})
                if reason:
                    result["inconclusive"].append({"persona": name, "path": path,
                                                   "status": status, "reason": reason})
                else:
                    result["checked"] += 1
            for case, expected in access_targets.get((name, path), []):
                if reason:
                    result["inconclusive"].append({"case": case["id"], "persona": name,
                                                   "status": status, "reason": reason})
                elif expected == "deny" and 200 <= status < 300:
                    result["findings"].append({"kind": "unexpected_access", "case": case["id"],
                                               "persona": name, "path": path, "status": status})
                    counts = result["unexpected_access_by_persona"]
                    counts[name] = counts.get(name, 0) + 1
                    result["access_checked"] += 1
                elif (expected == "deny" and status in (401, 403, 404)) or (
                        expected == "allow" and 200 <= status < 300):
                    result["access_checked"] += 1
                else:
                    result["inconclusive"].append({"case": case["id"], "persona": name,
                                                   "status": status, "reason": "unexpected status"})
    return result


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-url", required=True, help="HTTP loopback origin of disposable server")
    parser.add_argument("--manifest", type=Path, required=True, help="JSON marker and path fixture")
    parser.add_argument("--policy-dir", type=Path, default=DEFAULT_POLICY)
    parser.add_argument("--credential", action="append", default=[], metavar="NAME=FILE",
                        help="JSON username/password file for one persona")
    args = parser.parse_args(argv)
    try:
        manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
        if not isinstance(manifest, dict):
            raise ValueError("manifest must be an object")
        credentials = {}
        for item in args.credential:
            name, separator, filename = item.partition("=")
            if not separator or not name or not filename:
                raise ValueError("credential must be NAME=FILE")
            credentials[name] = json.loads(Path(filename).read_text(encoding="utf-8"))
        routes, skipped = policy_paths(args.policy_dir, manifest.get("placeholders", {}))
        generated = (policy_access_cases(args.policy_dir, manifest.get("placeholders", {}), credentials)
                     if manifest.get("policy_access") else [])
        manifest["access"] = generated + manifest.get("access", [])
        manifest["paths"] = routes + manifest.get("paths", [])
        result = scan(args.base_url, manifest, credentials)
        result["policy_access_cases"] = len(generated)
        result["routes_discovered"] = len(routes) + len(skipped)
        result["routes_skipped"] = skipped
    except (OSError, json.JSONDecodeError, ValueError) as error:
        print(json.dumps({"error": str(error)}, ensure_ascii=False))
        return 2
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 1 if result["findings"] else 2 if result["inconclusive"] or result["routes_skipped"] else 0


if __name__ == "__main__":
    sys.exit(main())
