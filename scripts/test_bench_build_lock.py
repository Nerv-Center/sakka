"""Verify benchmark isolation and distinguish request from publication outcomes."""
from __future__ import annotations

import hashlib
import io
import json
import sqlite3
import tempfile
import time
import unittest
from contextlib import closing, contextmanager, redirect_stdout
from itertools import count
from pathlib import Path
from unittest.mock import Mock, patch

from _bench_build_lock import (
    Reply, classify_outcomes, cold_phase, legacy_run, managed_comparison, managed_plan,
    managed_post, observe_managed, prepare_seed, provision_logouts, read_baseline,
    reset_caches, run, settle, summarize_cold, summarize_managed, timed_probe, watch_build,
)


class BenchBuildLockTests(unittest.TestCase):
    def test_existing_run_directory_is_never_reused(self) -> None:
        with tempfile.TemporaryDirectory() as root:
            occupied = Path(root) / "occupied"
            occupied.mkdir()
            marker = occupied / "keep"
            marker.write_text("untouched", encoding="utf-8")
            with self.assertRaises(FileExistsError):
                run(Path(root) / "sakka", occupied, Path(root) / "seed")
            self.assertEqual(marker.read_text(encoding="utf-8"), "untouched")

    def test_reset_removes_only_compile_cache_and_card_store(self) -> None:
        with tempfile.TemporaryDirectory() as root:
            site = Path(root)
            (site / ".sakka-cache").touch()
            (site / ".sakka-cards").mkdir()
            (site / ".sakka-cards" / "card.jpg").touch()
            (site / "sakka.toml").touch()
            reset_caches(site)
            reset_caches(site)
            self.assertEqual(list(site.iterdir()), [site / "sakka.toml"])

    def test_classifies_saved_timeouts_and_terminal_failures(self) -> None:
        legacy = [
            {"status": "timeout", "exists_api": 200, "stored": True},
            {"status": 504, "exists_api": 404, "stored": False},
            {"status": 200, "exists_api": 200, "stored": True},
            {"status": 500, "exists_api": 200, "stored": True},
        ]
        managed = [
            {"end": "succeeded", "stored": True},
            {"end": "failed", "stored": False},
            {"end": "unfinished", "stored": False},
            {"end": "not queued", "stored": False},
        ]
        counts = classify_outcomes(legacy, managed)
        self.assertEqual(counts["saved_after_timeout"], 1)
        self.assertEqual(counts["terminal_failures"], 1)
        self.assertEqual(counts["unfinished"], 1)

    def test_seed_manifest_cannot_authorize_extra_content(self) -> None:
        with tempfile.TemporaryDirectory() as root:
            path = Path(root)
            (path / "engine" / "scaffold" / "content" / "example").mkdir(parents=True)
            seed = path / "seed"
            with patch("_bench_build_lock.ROOT", path), patch("_bench_build_lock.POST_COUNT", 2):
                manifest, created = prepare_seed(seed)
                self.assertTrue(created)
                with self.assertRaisesRegex(ValueError, "closed benchmark fixture"):
                    prepare_seed(seed)
                seal = seed / "manifest.json"
                seal.write_text(json.dumps(manifest), encoding="utf-8")
                self.assertEqual(prepare_seed(seed), (manifest, False))

                payload = b"unrecognized fixture data"
                (seed / "site" / "extra").write_bytes(payload)
                manifest["files"]["extra"] = hashlib.sha256(payload).hexdigest()
                seal.write_text(json.dumps(manifest), encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "provenance"):
                    prepare_seed(seed)

    def test_logouts_are_provisioned_before_probing_and_used_once(self) -> None:
        server = Mock()
        server.login.side_effect = ["session-one", "session-two"]
        results = Mock()
        results.elapsed.return_value = 1.0
        server.call.return_value = Reply(204, 0.1)
        cookies = provision_logouts(server, results, "holds", 2)
        self.assertEqual(list(cookies), ["session-one", "session-two"])
        self.assertFalse(server.call.called)
        for _ in range(2):
            timed_probe(server, results, "holds", "hold_logout", "POST", "/api/auth/logout", cookies.popleft())
        self.assertEqual(server.login.call_count, 2)
        self.assertEqual([call.args[2] for call in server.call.call_args_list], ["session-one", "session-two"])

    def test_build_window_excludes_acceptance_and_unconfirmed_edge(self) -> None:
        states = {"requested_at": 5, "building_at": 8, "last_building_at": 12, "ended_at": 14}
        self.assertEqual([cold_phase(t, states) for t in (1, 6, 9, 13, 15)],
                         ["pre_build", "unconfirmed", "building", "unconfirmed", "post_build"])
        self.assertEqual(cold_phase(7, {"requested_at": 5, "ended_at": 8}), "unconfirmed")

    def test_worker_exception_is_recorded_with_latency(self) -> None:
        server = Mock()
        server.call.side_effect = BrokenPipeError()
        results = Mock()
        results.elapsed.return_value = 2.0
        row = timed_probe(server, results, "holds", "hold_logout", "POST", "/api/auth/logout")
        self.assertEqual(row["status"], "worker_error:BrokenPipeError")
        self.assertGreaterEqual(row["took_s"], 0)
        results.record.assert_called_once()

    def test_build_watcher_records_failed_status_requests_and_transitions(self) -> None:
        server = Mock()
        server.call.side_effect = [
            Reply(202, 0.01, b'{"id":"job"}'),
            Reply(504, 1.1),
            Reply(200, 0.02, b'{"status":"building"}'),
            Reply(200, 0.01, b'{"status":"succeeded"}'),
        ]
        results, stop = Mock(), Mock()
        stop.is_set.return_value = False
        states = {}
        watch_build(server, results, "session", "writer", states, stop, time.monotonic() + 1)
        polls = [event.kwargs for event in results.record.call_args_list if event.args[0] == "request"]
        self.assertEqual([(p["status"], p["state"]) for p in polls],
                         [(504, None), (200, "building"), (200, "succeeded")])
        self.assertEqual(polls[0]["took_s"], 1.1)
        self.assertEqual(states["end"], "succeeded")

    def test_candidate_keeps_baseline_full_width_even_after_a_slow_operation(self) -> None:
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "measurements.jsonl"
            path.write_text('{"event":"managed_size_selected","serial":20,"concurrent":20}\n', encoding="utf-8")
            inherited, stages = read_baseline(str(path))
            self.assertEqual(stages, {})
        self.assertEqual(managed_plan({"end": "unfinished"}, inherited), (20, 20))
        self.assertEqual(managed_plan({"end": "unfinished"}, None), (5, 10))
        baseline = {"count": 5, "parallel": 1, "attempted": 1, "completed_in_window": 0}
        candidate = {"count": 5, "parallel": 1, "attempted": 5, "completed_in_window": 5}
        self.assertEqual(managed_comparison(candidate, baseline), "inconclusive")
        self.assertEqual(managed_comparison(candidate, candidate), "matched")

    def test_bounded_settling_distinguishes_late_receipt_from_unknown(self) -> None:
        rows = [{"index": 1}, {"index": 2}]
        observations = {1: iter(["unknown", "stored"]), 2: iter(["unknown", "unknown"])}
        with patch("_bench_build_lock.time.monotonic", side_effect=[0, 0, 2]), \
                patch("_bench_build_lock.time.sleep"):
            settle(rows, lambda row: next(observations[row["index"]]), limit=1)
        self.assertEqual([row["durable"] for row in rows], ["stored", "unknown"])

    def test_busy_reconciliation_reports_unknown_in_both_publish_summaries(self) -> None:
        busy = sqlite3.OperationalError("database is locked")
        busy.sqlite_errorcode = sqlite3.SQLITE_BUSY
        server = Mock()
        server.call.return_value = Reply(200, 0.1)
        server.log_counts.return_value = {}
        results = Mock()
        results.elapsed.return_value = 0.0
        rows = [{"end": "succeeded", "create_request_id": "create", "publish_request_id": "publish"}]
        with tempfile.TemporaryDirectory() as root:
            site = Path(root)
            with patch("_bench_build_lock.database", side_effect=busy), \
                    patch("_bench_build_lock.category", return_value="fixture"), \
                    patch("_bench_build_lock.time.monotonic", side_effect=count(step=121)):
                self.assertFalse(legacy_run(server, site, results, "session", "Publish Serial", 1))
                self.assertFalse(settle(rows, lambda row: observe_managed(site, row), limit=1))
                self.assertFalse(summarize_managed(server, results, "Managed Serial", rows, 1, 0, {}, None))

        legacy = next(event.kwargs for event in results.record.call_args_list if event.args[0] == "legacy_finished")
        managed = next(event.kwargs for event in results.record.call_args_list if event.args[0] == "managed_finished")
        self.assertEqual(legacy["durable"], {"unknown": 120})
        self.assertEqual(legacy["drain"], "inconclusive")
        self.assertEqual(legacy["storage_unavailable"], 120)
        self.assertEqual(legacy["stored"], 0)
        self.assertEqual(legacy["counts"]["reported_success_missing"], 0)
        self.assertEqual(legacy["counts"]["legacy_storage_disagreements"], 0)
        self.assertEqual(legacy["file_storage_disagreements"], 0)
        self.assertEqual(managed["drain"], "inconclusive")
        self.assertEqual(managed["full"]["storage_unavailable"], 1)
        self.assertEqual(managed["full"]["stored"], 0)
        self.assertEqual(managed["full"]["completed_in_window"], 0)
        self.assertEqual(managed["full"]["counts"]["managed_reported_success_missing"], 0)
        self.assertIsNone(rows[0]["stored"])
        self.assertIsNone(rows[0]["end_db"])

    def test_cold_summary_marks_unobserved_contention_insufficient(self) -> None:
        results = Mock()
        states = {"requested_at": 1, "ended_at": 2, "end": "succeeded"}
        self.assertIs(summarize_cold(results, "writer", [], states, {}, 1), False)
        self.assertEqual(results.record.call_args.kwargs["measurement"], "insufficient")

    def test_managed_late_completion_is_censored_for_latency(self) -> None:
        server = Mock()
        server.call.side_effect = [
            Reply(200, 0.1, b'{"postId":"post","draftRevision":"1"}'),
            Reply(202, 0.1, b'{"id":"job","status":"succeeded"}'),
        ]
        results = Mock()
        with patch("_bench_build_lock.time.monotonic", side_effect=[0, 0, 1, 3]):
            row = managed_post(server, results, "session", "Managed Serial", "fixture", 1, 2)
        self.assertEqual(row["end"], "unfinished")
        self.assertNotIn("to_end_s", row)
        self.assertIn("create_request_id", row)
        self.assertIn("publish_request_id", row)

    def test_timed_out_create_and_publish_use_sqlite_receipts(self) -> None:
        with tempfile.TemporaryDirectory() as root:
            site = Path(root)
            create = {"create_request_id": "create", "create_status": 504, "end": "unfinished"}
            publish = create | {"publish_request_id": "publish", "publish_status": 504}
            database = site / "sakka.sqlite"
            with closing(sqlite3.connect(database)) as conn:
                conn.executescript(
                    "CREATE TABLE post_document_creation_receipts (space, request_id, post_id);"
                    "CREATE TABLE publication_operations (resource_kind, request_id, status);"
                    "CREATE TABLE post_published_sources (post_id);"
                )
                self.assertEqual(observe_managed(site, create), "unknown")
                conn.executescript(
                    "INSERT INTO post_document_creation_receipts VALUES ('example', 'create', 'post');"
                    "INSERT INTO publication_operations VALUES ('post', 'publish', 'building');"
                )
                self.assertEqual(observe_managed(site, create), "draft_only")
                self.assertEqual(observe_managed(site, publish), "unknown")
                conn.executescript(
                    "UPDATE publication_operations SET status = 'succeeded';"
                    "INSERT INTO post_published_sources VALUES ('post');"
                )
                self.assertEqual(observe_managed(site, publish), "succeeded")
                self.assertEqual(publish["end"], "unfinished")
                self.assertTrue(publish["stored"])

    def test_inconclusive_workloads_stop_before_other_fixtures_start(self) -> None:
        with tempfile.TemporaryDirectory() as root:
            path = Path(root)
            binary = path / "sakka"
            binary.touch()
            started, stopped = [], []

            @contextmanager
            def fixture(_, output, _seed, _results, _manifest, name):
                self.assertEqual(started, stopped)
                started.append(name)
                try:
                    yield output / "site", Mock()
                finally:
                    stopped.append(name)

            with redirect_stdout(io.StringIO()), patch("_bench_build_lock.sys.platform", "linux"), \
                    patch("_bench_build_lock.os.access", return_value=True), \
                    patch("_bench_build_lock.read_baseline", return_value=(None, {})), \
                    patch("_bench_build_lock.prepare_seed", return_value=({"files": {}}, False)), \
                    patch("_bench_build_lock.fixture", side_effect=fixture), \
                    patch("_bench_build_lock.bootstrap", return_value="session"), \
                    patch("_bench_build_lock.sample_build", side_effect=[True, False, True]) as cold, \
                    patch("_bench_build_lock.time.sleep"), \
                    patch("_bench_build_lock.legacy_run", side_effect=[False, True]), \
                    patch("_bench_build_lock.managed_serial", return_value=(10, False)), \
                    patch("_bench_build_lock.managed_parallel", return_value=True):
                run(binary, path / "run", path / "seed")
            self.assertEqual(started, ["Cold Builds", "Publish Serial", "Publish Parallel",
                                       "Managed Serial", "Managed Parallel"])
            self.assertEqual(stopped, started)
            self.assertEqual([call.args[-1] for call in cold.call_args_list], ["plain", "writer", "holds"])
            lines = (path / "run" / "measurements.jsonl").read_text(encoding="utf-8").splitlines()
            self.assertEqual(json.loads(lines[-1])["inconclusive_workloads"],
                             ["Cold Builds", "Publish Serial", "Managed Serial"])


if __name__ == "__main__":
    unittest.main()
