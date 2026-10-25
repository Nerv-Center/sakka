#!/usr/bin/env python3
"""Read-only confidentiality sweep against a disposable loopback Sakka server.

Run inside WSL. A manifest supplies non-public canaries and path parameters;
credentials are read from separate JSON files, never printed. The checker
enumerates GET routes from Sakka's policy files and supplements them with
manifest paths for query variants. A clean run means only that these markers
were absent from the exercised responses, not that the service has no leaks.

Manifest shape (canary values must be seeded in the disposable target):
  {"placeholders": {"space": "private", "category": "general", "slug": "locked"},
   "paths": ["/api/posts?space=private"],
   "markers": [{"id": "private-title", "value": "UNIQUE-ASCII-CANARY",
                "deny": ["anonymous", "viewer"],
                "control": {"persona": "admin",
                            "path": "/api/spaces/private/general/posts/locked"}}]}

Example inside WSL, with Sakka already running on a disposable copy:
  python3 scripts/_check_leaks.py --base-url http://127.0.0.1:4444 \
    --manifest /tmp/leak-manifest.json \
    --credential admin=/tmp/admin-credentials.json \
    --credential viewer=/tmp/viewer-credentials.json

Exit 0: tested markers absent and all probes conclusive; 1: marker exposed;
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


def policy_paths(directory: Path, placeholders: dict[str, str]) -> tuple[list[str], list[str]]:
    patterns: set[str] = set()
    for source in sorted(directory.glob("*_routes.rs")):
        patterns.update(GET_ROUTE.findall(source.read_text(encoding="utf-8")))
    if not patterns:
        raise ValueError("no GET routes found in policy directory")
    paths: list[str] = []
    skipped: list[str] = []
    for pattern in sorted(patterns):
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
        if missing:
            skipped.append(pattern)
        else:
            paths.append("/api" + path)
    return paths, skipped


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
    if not markers or any(not marker.get("id") or not marker.get("value") or not marker.get("deny") for marker in markers):
        raise ValueError("manifest must contain named, nonempty markers with denied personas")
    paths = list(dict.fromkeys(_safe_path(path) for path in manifest.get("paths", [])))
    if not paths:
        raise ValueError("no paths to check")

    openers = {"anonymous": _opener()}
    for name, login in credentials.items():
        if name == "anonymous" or not name or not login.get("username") or not login.get("password"):
            raise ValueError("invalid credential entry")
        opener = _opener()
        payload = json.dumps(login).encode("utf-8")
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
        openers[name] = opener

    unknown = sorted({name for marker in markers for name in marker["deny"]} - openers.keys())
    if unknown:
        raise ValueError(f"missing credentials for personas: {', '.join(unknown)}")

    result: dict = {"checked": 0, "findings": [], "inconclusive": []}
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
    for name, opener in openers.items():
        relevant = [marker for marker in markers if name in marker["deny"]]
        if not relevant:
            continue
        for path in paths:
            try:
                status, body, reason, headers = _request(opener, base + path, max_bytes=max_bytes)
            except (urllib.error.URLError, TimeoutError, OSError):
                status, body, reason, headers = 0, b"", "transport failure", b""
            for marker in relevant:
                if marker["value"].encode("utf-8") in body + headers:
                    result["findings"].append({"persona": name, "path": path, "marker": marker["id"]})
            if reason:
                result["inconclusive"].append({"persona": name, "path": path, "status": status,
                                               "reason": reason})
                continue
            result["checked"] += 1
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
        manifest["paths"] = routes + manifest.get("paths", [])
        result = scan(args.base_url, manifest, credentials)
        result["routes_discovered"] = len(routes) + len(skipped)
        result["routes_skipped"] = skipped
    except (OSError, json.JSONDecodeError, ValueError) as error:
        print(json.dumps({"error": str(error)}, ensure_ascii=False))
        return 2
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 1 if result["findings"] else 2 if result["inconclusive"] or result["routes_skipped"] else 0


if __name__ == "__main__":
    sys.exit(main())
