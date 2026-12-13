"""CI's compile cache: restoring never fails a build, and only fitting, pinned snapshots are used."""
from contextlib import ExitStack, redirect_stdout
import hashlib
import io
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest import mock

import _compile_cache as cache

RUSTC = "rustc 1.100.0 (0123456789 2026-11-20)"
COMMIT = "c" * 40
ACCOUNT = "0123456789abcdef0123456789abcdef"


def snapshot_bytes(files: dict[str, bytes], extra: tarfile.TarInfo | None = None) -> bytes:
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w") as tar:
        for name, data in files.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            tar.addfile(info, io.BytesIO(data))
        if extra is not None:
            tar.addfile(extra)
    return buffer.getvalue()


class CacheTestCase(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: shutil.rmtree(self.root, ignore_errors=True))
        self.stack = ExitStack()
        self.addCleanup(self.stack.close)
        for name, value in (("CACHE", self.root / "target/compile-cache"), ("PINS", self.root / "compile-cache.json"),
                            ("SCCACHE", self.root / "target/tools/bin/sccache")):
            self.stack.enter_context(mock.patch.object(cache, name, value))
        self.stack.enter_context(mock.patch.object(cache, "rustc_version", return_value=RUSTC))
        self.environ = {"COMPILE_CACHE_READ_KEY_ID": "id", "COMPILE_CACHE_READ_SECRET": "secret",
                        "COMPILE_CACHE_ACCOUNT_ID": ACCOUNT}
        self.stack.enter_context(mock.patch.dict(os.environ, self.environ, clear=False))
        os.environ.pop("COMPILE_CACHE", None)
        self.objects = {}
        self.requests = []
        self.seconds = []

    def pin(self, name: str, data: bytes, rustc: str = RUSTC) -> str:
        sha256 = hashlib.sha256(data).hexdigest()
        cache.write_pin(cache.PINS, name, sha256, rustc, COMMIT)
        self.objects[cache.object_url(ACCOUNT, name, sha256)] = data
        return sha256

    def fake_curl(self, method, url, file, access, seconds):
        self.requests.append((method, url, (access.key_id, access.secret)))
        self.seconds.append(seconds)
        if method == "PUT":
            self.objects[url] = Path(file).read_bytes()
            return 200
        if url not in self.objects:
            return 404
        Path(file).write_bytes(self.objects[url])
        return 200

    def install_sccache(self):
        cache.SCCACHE.parent.mkdir(parents=True, exist_ok=True)
        cache.SCCACHE.write_bytes(b"sccache")

    def run_restore(self, *names, sccache=None):
        output = io.StringIO()
        sccache = sccache or mock.Mock(side_effect=self.install_sccache)
        with mock.patch.object(cache, "curl", side_effect=self.fake_curl), \
                mock.patch.object(cache, "install_pinned_sccache", sccache), \
                mock.patch.object(sys, "argv", ["_compile_cache.py", "restore", *names]), redirect_stdout(output):
            cache.main()
        return output.getvalue()


class RestoreTests(CacheTestCase):
    def test_a_fitting_pin_is_downloaded_checked_and_unpacked(self):
        sha256 = self.pin("dev", snapshot_bytes({"a/entry": b"compiled", "b/other": b"more"}))
        output = self.run_restore("dev")
        self.assertEqual(b"compiled", (cache.CACHE / "dev/a/entry").read_bytes())
        self.assertIn(f"✓ compile-cache  dev  0 MB snapshot {sha256[:16]}", output)
        self.assertEqual([("GET", cache.object_url(ACCOUNT, "dev", sha256), ("id", "secret"))], self.requests)
        self.assertEqual(["dev"], [path.name for path in cache.CACHE.iterdir()])

    def assert_uncached(self, output: str, name: str, reason: str):
        self.assertEqual(1, output.count(f"! compile-cache  {name} not restored: "), output)
        self.assertIn(reason, output)
        self.assertIn("building uncached", output)
        self.assertFalse((cache.CACHE / name).exists())
        self.assertFalse((cache.CACHE / f"{name}.partial").exists())

    def test_without_a_pin_nothing_is_downloaded(self):
        sccache = mock.Mock()
        output = self.run_restore("dev", "clippy", sccache=sccache)
        self.assert_uncached(output, "dev", "no snapshot pinned")
        self.assert_uncached(output, "clippy", "no snapshot pinned")
        self.assertEqual([], self.requests)
        sccache.assert_not_called()

    def test_a_pin_for_another_toolchain_is_not_downloaded(self):
        self.pin("dev", snapshot_bytes({"a": b"x"}), rustc="rustc 1.99.0 (abc 2026-10-01)")
        output = self.run_restore("dev")
        self.assert_uncached(output, "dev", "built with rustc 1.99.0 (abc 2026-10-01), this step has " + RUSTC)
        self.assertEqual([], self.requests)

    def test_a_missing_object_or_refused_token_builds_uncached(self):
        sha256 = self.pin("dev", snapshot_bytes({"a": b"x"}))
        del self.objects[cache.object_url(ACCOUNT, "dev", sha256)]
        self.assert_uncached(self.run_restore("dev"), "dev", "HTTP 404")

    def test_a_download_that_does_not_match_the_pin_is_not_unpacked(self):
        sha256 = self.pin("dev", snapshot_bytes({"a": b"x"}))
        self.objects[cache.object_url(ACCOUNT, "dev", sha256)] = snapshot_bytes({"a": b"changed"})
        self.assert_uncached(self.run_restore("dev"), "dev", "does not match the SHA-256")

    def test_a_truncated_snapshot_with_its_pinned_hash_leaves_nothing(self):
        data = snapshot_bytes({"a": b"x" * 4096})[:1000]
        self.pin("dev", data)
        self.assert_uncached(self.run_restore("dev"), "dev", "did not unpack")

    def test_a_snapshot_reaching_outside_its_directory_is_refused(self):
        for member in (tarfile.TarInfo("../escape"), tarfile.TarInfo("/absolute")):
            link = tarfile.TarInfo("link")
            link.type, link.linkname = tarfile.SYMTYPE, "/etc"
            for extra in (member, link):
                with self.subTest(member=extra.name):
                    self.objects.clear()
                    self.pin("dev", snapshot_bytes({"a": b"x"}, extra))
                    self.assert_uncached(self.run_restore("dev"), "dev", "not a plain file inside it")
                    self.assertFalse((self.root / "escape").exists())

    def test_one_failed_configuration_leaves_the_others_cached(self):
        self.pin("dev", snapshot_bytes({"a": b"x"}))
        self.pin("clippy", snapshot_bytes({"b": b"y"}))
        self.objects = {url: data for url, data in self.objects.items() if "/clippy/" not in url}
        output = self.run_restore("dev", "clippy")
        self.assertTrue((cache.CACHE / "dev/a").is_file())
        self.assert_uncached(output, "clippy", "HTTP 404")

    def test_without_credentials_or_sccache_every_configuration_builds_uncached(self):
        self.pin("dev", snapshot_bytes({"a": b"x"}))
        with mock.patch.dict(os.environ, {"COMPILE_CACHE_READ_SECRET": ""}):
            self.assert_uncached(self.run_restore("dev"), "dev", "COMPILE_CACHE_READ_SECRET is not set")
        for account in ("", "bucket.example.com/x", ACCOUNT.upper()):
            with self.subTest(account=account), mock.patch.dict(os.environ, {"COMPILE_CACHE_ACCOUNT_ID": account}):
                self.assert_uncached(self.run_restore("dev"), "dev", "COMPILE_CACHE_ACCOUNT_ID is not set or")
        missing = mock.Mock(side_effect=cache.Unavailable("sccache has no pinned build"))
        self.assert_uncached(self.run_restore("dev", sccache=missing), "dev", "sccache has no pinned build")
        self.assertEqual([], self.requests)

    def test_any_error_still_ends_the_step_successfully(self):
        self.pin("dev", snapshot_bytes({"a": b"x"}))
        for error in (RuntimeError("boom"), SystemExit("! sccache  replaced")):
            with self.subTest(error=type(error).__name__):
                output = self.run_restore("dev", sccache=mock.Mock(side_effect=error))
                self.assert_uncached(output, "dev", type(error).__name__)

    def test_a_stale_directory_is_replaced(self):
        (cache.CACHE / "dev/old").mkdir(parents=True)
        self.pin("dev", snapshot_bytes({"new": b"x"}))
        self.run_restore("dev")
        self.assertEqual(["new"], [path.name for path in (cache.CACHE / "dev").iterdir()])

    def test_downloads_stop_after_the_restore_time(self):
        self.pin("dev", snapshot_bytes({"a": b"x"}))
        self.pin("clippy", snapshot_bytes({"b": b"y"}))
        # The restore starts at 1000 s; dev starts 100 s later, clippy 295 s later.
        with mock.patch.object(cache.time, "monotonic", side_effect=[1000, 1100, 1295]):
            output = self.run_restore("dev", "clippy")
        self.assertTrue((cache.CACHE / "dev/a").is_file())
        self.assertEqual([cache.RESTORE_SECONDS - 100], self.seconds)
        self.assert_uncached(output, "clippy", f"took their {cache.RESTORE_SECONDS} s")

    def test_a_refresh_starts_from_empty_writable_directories(self):
        (cache.CACHE / "dev/old").mkdir(parents=True)
        sccache = mock.Mock(side_effect=self.install_sccache)
        with mock.patch.dict(os.environ, {"COMPILE_CACHE": "refresh"}):
            output = self.run_restore("dev", "clippy", sccache=sccache)
        sccache.assert_called_once_with()
        for name in ("dev", "clippy"):
            self.assertEqual([], list((cache.CACHE / name).iterdir()))
            self.assertIn(f"✓ compile-cache  {name}  empty, filled by this run", output)
        self.assertEqual([], self.requests)

    def test_a_refresh_never_builds_sccache(self):
        missing = mock.Mock(side_effect=cache.Unavailable("sccache has no pinned build"))
        with mock.patch.dict(os.environ, {"COMPILE_CACHE": "refresh"}), \
                mock.patch.object(cache.prebuilt, "install") as install:
            output = self.run_restore("dev", sccache=missing)
        install.assert_not_called()
        self.assert_uncached(output, "dev", "sccache has no pinned build")


class PinTests(CacheTestCase):
    def test_pins_round_trip_and_reject_bad_values(self):
        cache.write_pin(cache.PINS, "release-arm64", "a" * 64, RUSTC, COMMIT)
        self.assertEqual({"release-arm64": {"sha256": "a" * 64, "rustc": RUSTC, "commit": COMMIT}},
                         cache.read_pins(cache.PINS))
        for name, sha256, rustc, commit in (("wasm", "a" * 64, RUSTC, COMMIT), ("dev", "A" * 64, RUSTC, COMMIT),
                                            ("dev", "a" * 63, RUSTC, COMMIT), ("dev", "a" * 64, "", COMMIT),
                                            ("dev", "a" * 64, RUSTC, "c" * 39), ("dev", "a" * 64, RUSTC, "main")):
            with self.subTest(name=name, sha256=sha256[:2], rustc=rustc, commit=commit), \
                    self.assertRaises(ValueError):
                cache.write_pin(cache.PINS, name, sha256, rustc, commit)
        for pin in ({"sha256": "a" * 64, "rustc": RUSTC, "commit": COMMIT, "extra": "x"},
                    {"sha256": "a" * 64, "rustc": RUSTC}):
            cache.PINS.write_text(json.dumps({"dev": pin}))
            with self.subTest(keys=sorted(pin)), self.assertRaises(ValueError):
                cache.read_pins(cache.PINS)

    def test_the_repository_pins_are_valid(self):
        cache.read_pins(Path(__file__).resolve().parent / "compile-cache.json")

    def test_every_configuration_names_a_ci_step(self):
        self.assertEqual({"clippy", "dev", "release-amd64", "release-arm64", "postgres", "postgres-database"},
                         set(cache.CONFIGURATIONS))


class EnvironmentTests(CacheTestCase):
    def shell_lines(self, name: str, server_problem: str | None = None) -> dict[str, str]:
        output = io.StringIO()
        with mock.patch.object(cache, "start_server", return_value=server_problem), redirect_stdout(output), \
                mock.patch.object(sys, "stderr", io.StringIO()) as errors:
            cache.env(name)
        self.errors = errors.getvalue()
        lines = {}
        for line in output.getvalue().splitlines():
            words = shlex.split(line)
            self.assertEqual("export", words[0])
            variable, value = words[1].split("=", 1)
            lines[variable] = value
        return lines

    def test_without_a_cache_directory_the_step_builds_with_plain_rustc(self):
        self.install_sccache()
        self.assertEqual({}, self.shell_lines("dev"))
        (cache.CACHE / "dev").mkdir(parents=True)
        cache.SCCACHE.unlink()
        self.assertEqual({}, self.shell_lines("dev"))

    def test_a_restored_snapshot_is_read_only_and_a_refresh_writes(self):
        self.install_sccache()
        (cache.CACHE / "release-arm64").mkdir(parents=True)
        lines = self.shell_lines("release-arm64")
        sccache = str(cache.SCCACHE)
        self.assertEqual({"RUSTC_WRAPPER": str(cache.WRAPPER), "COMPILE_CACHE_SCCACHE": sccache,
                          "SCCACHE_DIR": str(cache.CACHE / "release-arm64"), "SCCACHE_LOCAL_RW_MODE": "READ_ONLY",
                          "SCCACHE_IDLE_TIMEOUT": "0", "SCCACHE_IGNORE_SERVER_IO_ERROR": "1",
                          "CC_x86_64_unknown_linux_gnu": f"{sccache} cc",
                          "CC_aarch64_unknown_linux_gnu": f"{sccache} aarch64-linux-gnu-gcc"}, lines)
        with mock.patch.dict(os.environ, {"COMPILE_CACHE": "refresh"}):
            self.assertEqual("READ_WRITE", self.shell_lines("release-arm64")["SCCACHE_LOCAL_RW_MODE"])
        # sccache keys every Rust compile on the CARGO_* variables, so none may differ between runs.
        self.assertFalse([name for name in lines if name.startswith("CARGO")])

    def test_only_the_cross_build_names_the_target_c_compiler(self):
        self.install_sccache()
        (cache.CACHE / "dev").mkdir(parents=True)
        self.assertNotIn("CC_aarch64_unknown_linux_gnu", self.shell_lines("dev"))

    def test_a_server_that_does_not_start_leaves_the_cache_out(self):
        self.install_sccache()
        (cache.CACHE / "dev").mkdir(parents=True)
        self.assertEqual({}, self.shell_lines("dev", server_problem="address in use"))
        self.assertIn("! compile-cache  dev  sccache did not start: address in use; building uncached", self.errors)

    def test_the_server_starts_on_the_configuration_cache(self):
        (cache.CACHE / "dev").mkdir(parents=True)
        for result, problem in ((subprocess.CompletedProcess([], 0, "", ""), None),
                                (subprocess.CompletedProcess([], 2, "", "sccache: error: timed out"),
                                 "sccache: error: timed out"),
                                (subprocess.TimeoutExpired("sccache", 60), "timed out after 60")):
            with self.subTest(problem=problem), \
                    mock.patch.object(cache.subprocess, "run", side_effect=[result]) as run:
                found = cache.start_server("dev")
                self.assertEqual(problem is None, found is None)
                if problem:
                    self.assertIn(problem, found)
                command, options = run.call_args.args[0], run.call_args.kwargs
                self.assertEqual([str(cache.SCCACHE), "--start-server"], command)
                self.assertEqual(str(cache.CACHE / "dev"), options["env"]["SCCACHE_DIR"])
                self.assertEqual("READ_ONLY", options["env"]["SCCACHE_LOCAL_RW_MODE"])


class StatsTests(CacheTestCase):
    STATS = {"cache_hits": {"counts": {"Rust": 650, "C/C++": 330, "Assembler": 15}},
             "cache_misses": {"counts": {"Rust": 5, "C/C++": 10}}, "cache_writes": 0}

    def test_a_reading_step_reports_its_hits(self):
        self.assertEqual("✓ compile-cache  dev  650 of 655 Rust and 345 of 355 C and assembler compiles from the snapshot",
                         cache.summary("dev", self.STATS))

    def test_a_refresh_reports_what_it_wrote(self):
        stats = {"cache_hits": {"counts": {}}, "cache_misses": {"counts": {"Rust": 655, "C/C++": 340}},
                 "cache_writes": 995}
        with mock.patch.dict(os.environ, {"COMPILE_CACHE": "refresh"}):
            self.assertEqual("✓ compile-cache  dev  wrote 995 entries: 655 Rust and 340 C and assembler compiles",
                             cache.summary("dev", stats))

    def test_stats_reads_sccache_and_stops_its_server(self):
        self.install_sccache()
        (cache.CACHE / "dev").mkdir(parents=True)
        calls = []

        def run(command, **options):
            calls.append((command[1:], options["env"]["SCCACHE_DIR"]))
            return subprocess.CompletedProcess(command, 0, json.dumps({"stats": self.STATS}), "")

        output = io.StringIO()
        with mock.patch.object(cache.subprocess, "run", side_effect=run), redirect_stdout(output):
            cache.stats("dev")
        self.assertIn("650 of 655 Rust", output.getvalue())
        self.assertEqual([(["--show-stats", "--stats-format=json"], str(cache.CACHE / "dev")),
                          (["--stop-server"], str(cache.CACHE / "dev"))], calls)

    def test_a_stats_problem_prints_a_warning_and_still_stops_the_server(self):
        self.install_sccache()
        (cache.CACHE / "dev").mkdir(parents=True)
        for answer in (subprocess.CompletedProcess([], 0, json.dumps({"stats": {"cache_hits": []}}), ""),
                       subprocess.CompletedProcess([], 0, json.dumps({"stats": {"cache_hits": {"counts": {"Rust": "x"}}}}), ""),
                       subprocess.CompletedProcess([], 0, "not json", ""),
                       subprocess.TimeoutExpired("sccache", 60), OSError("no such file")):
            with self.subTest(answer=repr(answer)[:60]):
                output = io.StringIO()
                with mock.patch.object(cache.subprocess, "run",
                                       side_effect=[answer, subprocess.TimeoutExpired("sccache", 120)]) as run, \
                        redirect_stdout(output):
                    cache.stats("dev")
                self.assertIn("! compile-cache  dev  sccache gave no statistics:", output.getvalue())
                self.assertIn("! compile-cache  dev  sccache did not stop:", output.getvalue())
                self.assertEqual(["--stop-server"], run.call_args.args[0][1:])

    def test_stats_prints_nothing_without_a_cache(self):
        output = io.StringIO()
        with mock.patch.object(cache.subprocess, "run") as run, redirect_stdout(output):
            cache.stats("dev")
        run.assert_not_called()
        self.assertEqual("", output.getvalue())


class UploadTests(CacheTestCase):
    def setUp(self):
        super().setUp()
        self.stack.enter_context(mock.patch.dict(os.environ, {
            "COMPILE_CACHE": "refresh", "COMPILE_CACHE_UPLOAD_KEY_ID": "upload-id",
            "COMPILE_CACHE_UPLOAD_SECRET": "upload-secret"}))

    def run_upload(self, *names):
        output = io.StringIO()
        with mock.patch.object(cache, "curl", side_effect=self.fake_curl), \
                mock.patch.object(cache, "source_commit", return_value=COMMIT), redirect_stdout(output):
            cache.upload(list(names))
        return output.getvalue()

    def test_an_upload_is_named_by_its_hash_and_restores_to_the_same_files(self):
        (cache.CACHE / "dev/a").mkdir(parents=True)
        (cache.CACHE / "dev/a/entry").write_bytes(b"compiled")
        output = self.run_upload("dev")
        [(method, url, credentials)] = self.requests
        self.assertEqual(("PUT", ("upload-id", "upload-secret")), (method, credentials))
        sha256 = hashlib.sha256(self.objects[url]).hexdigest()
        self.assertEqual(cache.object_url(ACCOUNT, "dev", sha256), url)
        self.assertEqual([cache.UPLOAD_SECONDS], self.seconds)
        pin = f"python3 scripts/_compile_cache.py pin dev {sha256} {shlex.quote(RUSTC)} {COMMIT}"
        self.assertIn(pin, output)
        self.assertIn(f"built from {COMMIT}", output)
        self.assertEqual([], list(cache.CACHE.glob("*.tar")))
        # The printed pin, then a regular run, gives back the same files.
        cache.write_pin(cache.PINS, *shlex.split(pin)[3:])
        shutil.rmtree(cache.CACHE)
        os.environ.pop("COMPILE_CACHE")
        self.run_restore("dev")
        self.assertEqual(b"compiled", (cache.CACHE / "dev/a/entry").read_bytes())

    def test_an_empty_or_missing_cache_fails_the_upload(self):
        (cache.CACHE / "dev").mkdir(parents=True)
        with self.assertRaises(SystemExit):
            self.run_upload("dev", "clippy")
        self.assertEqual([], self.requests)

    def test_a_cache_holding_a_link_is_not_uploaded(self):
        (cache.CACHE / "dev").mkdir(parents=True)
        (cache.CACHE / "dev/entry").write_bytes(b"compiled")
        try:
            (cache.CACHE / "dev/link").symlink_to(cache.CACHE / "dev/entry")
        except OSError:
            self.skipTest("this account cannot create symbolic links")
        with self.assertRaises(SystemExit):
            self.run_upload("dev")
        self.assertEqual([], self.requests)
        self.assertEqual([], list(cache.CACHE.glob("*.tar")))

    def test_only_a_refresh_uploads(self):
        os.environ.pop("COMPILE_CACHE")
        with self.assertRaises(SystemExit):
            self.run_upload("dev")


class CurlTests(unittest.TestCase):
    ACCESS = cache.Access(ACCOUNT, "id", "secret")

    def test_the_bucket_lies_in_the_account(self):
        self.assertEqual(f"https://{ACCOUNT}.r2.cloudflarestorage.com/ci-compile-cache/sakka/dev/{'a' * 64}.tar",
                         cache.object_url(ACCOUNT, "dev", "a" * 64))

    def test_credentials_reach_curl_on_its_input_only(self):
        with mock.patch.object(cache.subprocess, "run",
                               return_value=subprocess.CompletedProcess([], 0, "200", "")) as run:
            self.assertEqual(200, cache.curl("GET", "https://bucket/sakka/dev/x.tar", Path("out.tar"),
                                             cache.Access(ACCOUNT, "id", 'se"cret'), 240))
        command, options = run.call_args.args[0], run.call_args.kwargs
        self.assertNotIn('se"cret', " ".join(command))
        # The time limit covers every try, and the process ends soon after it.
        for option in ("--max-time", "--retry-max-time"):
            self.assertEqual("240", command[command.index(option) + 1])
        self.assertEqual(245, options["timeout"])
        self.assertEqual('user = "id:se\\"cret"\n', options["input"])
        self.assertIn("x-amz-content-sha256: UNSIGNED-PAYLOAD", command)
        self.assertEqual(["--config", "-"], command[command.index("--config"):command.index("--config") + 2])

    def test_a_curl_failure_is_reported_not_raised_as_a_crash(self):
        message = f"curl: (6) Could not resolve host: {ACCOUNT}.r2.cloudflarestorage.com"
        with mock.patch.object(cache.subprocess, "run", return_value=subprocess.CompletedProcess([], 6, "000", message)):
            with self.assertRaises(cache.Unavailable) as raised:
                cache.curl("GET", cache.object_url(ACCOUNT, "dev", "a" * 64), Path("out"), self.ACCESS, 60)
        # The warning goes to the log, which must not show the account ID.
        self.assertEqual("curl exited with 6: curl: (6) Could not resolve host: ACCOUNT_ID.r2.cloudflarestorage.com",
                         str(raised.exception))
        with mock.patch.object(cache.subprocess, "run", side_effect=subprocess.TimeoutExpired("curl", 65)):
            with self.assertRaisesRegex(cache.Unavailable, "more than 60 s"):
                cache.curl("GET", "https://bucket/x", Path("out"), self.ACCESS, 60)


@unittest.skipUnless(os.name == "posix", "the wrapper runs under a POSIX shell")
class WrapperTests(unittest.TestCase):
    def run_wrapper(self, manifest_dir: str, cargo_home: str = "/cargo") -> str:
        with tempfile.TemporaryDirectory() as root:
            fake = Path(root) / "sccache"
            fake.write_text('#!/bin/sh\necho "sccache $*"\n')
            fake.chmod(0o755)
            environ = dict(os.environ, CARGO_HOME=cargo_home, CARGO_MANIFEST_DIR=manifest_dir,
                           COMPILE_CACHE_SCCACHE=str(fake))
            return subprocess.run([str(cache.WRAPPER), "echo", "rustc", "--crate-name", "x"], env=environ,
                                  check=True, capture_output=True, text=True).stdout.strip()

    def test_only_crates_under_cargo_home_go_through_sccache(self):
        self.assertEqual("sccache echo rustc --crate-name x", self.run_wrapper("/cargo/registry/src/index/serde-1.0.0"))
        self.assertEqual("sccache echo rustc --crate-name x", self.run_wrapper("/cargo/git/checkouts/kiban-1/abc"))
        self.assertEqual("rustc --crate-name x", self.run_wrapper("/woodpecker/src/sakka/engine"))
        self.assertEqual("rustc --crate-name x", self.run_wrapper("/cargo-other/registry/x"))

    def test_a_trailing_slash_on_cargo_home_still_matches(self):
        self.assertEqual("sccache echo rustc --crate-name x",
                         self.run_wrapper("/cargo/registry/src/index/serde-1.0.0", cargo_home="/cargo/"))


if __name__ == "__main__":
    unittest.main()
