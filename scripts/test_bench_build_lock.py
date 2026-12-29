"""Verify benchmark isolation and distinguish request from publication outcomes."""
from __future__ import annotations

import hashlib
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from _bench_build_lock import classify_outcomes, prepare_seed, reset_caches, run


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


if __name__ == "__main__":
    unittest.main()
