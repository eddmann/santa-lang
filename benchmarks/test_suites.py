"""Independent benchmark selection, warm timings and fleet coverage accounting."""
import json
from unittest import TestCase

import run
import scorecard
import workloads


class Suites(TestCase):
    def test_disjoint(self):
        selected = [w for s in workloads.SUITES for w in workloads.select([s], [], False)]
        self.assertCountEqual(selected, workloads.WORKLOADS)
        self.assertEqual(len(workloads.select(["aoc"], [], True)), 3)
        self.assertEqual(len(workloads.select(["stdlib"], ["histogram"], False)), 1)
        with self.assertRaises(ValueError):
            workloads.select(["stdlib"], ["range-map"], False)
        with self.assertRaises(ValueError):
            workloads.select(["stdlib"], [], True)

    def test_batch(self):
        doc = dict(type="solution", console=[], status="complete",
                   part_one=dict(value="7", status="complete", duration_ms=10),
                   part_two=dict(value="4", status="complete", duration_ms=14))
        self.assertEqual(run.validate_batch(json.dumps(doc), 7, 4),
                         dict(first_ms=10, warm_ms=3.5))
        for key, val in [("duration_ms", -1), ("duration_ms", True), ("value", "3"),
                         ("status", "error")]:
            bad = dict(doc, part_two={**doc["part_two"], key: val})
            with self.assertRaises(ValueError):
                run.validate_batch(json.dumps(bad), 7, 4)
        with self.assertRaises(ValueError):
            run.validate_batch(json.dumps(doc), 8, 4)

    def test_inputs(self):
        for n in [1, 5, 97, 256, 302]:
            freqs = [0] * 97
            for i in range(n):
                freqs[i * 17 % 97] += 1
            self.assertEqual(workloads.histogram(n), sum(v * v for v in freqs))
            self.assertEqual(workloads.byte_sum(n), sum(i % 256 for i in range(n)))


def report(engines=scorecard.FLEET):
    return dict(repeat=2, manifest_sha="sample", budget=12,
                launcher_sha={e: "build" for e in engines},
                samples=[dict(case=k, engine=m, trial=t, status="ok", cpu=4, wall=6,
                              rss_kib=128) for m in engines for k in ["a", "b"] for t in (1, 2)])


class Targets(TestCase):
    def test_thresholds_require_every_trial(self):
        data = report()
        for row in data["samples"]:
            if row["trial"] == 1 and row["engine"] == "rudolph":
                row["cpu"] = 5 if row["case"] == "a" else 12
        scores = scorecard.score(data)
        self.assertEqual(scores["gold"]["passed"], 0)
        self.assertEqual(scores["silver"]["misses"], ["b"])
        self.assertEqual(scores["under_12_on_any_selected"], 2)

    def test_distributions_keep_censored_trials_visible(self):
        data = report(["rudolph"])
        data["samples"][1].update(cpu=6, wall=9, rss_kib=512)
        data["samples"][3].update(status="timeout", cpu=12, rss_kib=2048)
        self.assertNotIn("measurements", scorecard.score(data))
        result = scorecard.score(data, details=True)
        self.assertEqual(result["gold"]["passed"], 0)
        a = result["measurements"]["a"]["rudolph"]
        self.assertEqual(a["median"], dict(cpu=5, wall=7.5, rss_kib=320))
        self.assertEqual(a["worst"], dict(cpu=6, wall=9))
        b = result["measurements"]["b"]["rudolph"]
        self.assertEqual(b["statuses"], dict(ok=1, timeout=1))
        self.assertIsNone(b["median"])
        self.assertIsNone(b["worst"])
        self.assertEqual(b["peak_rss_kib"], 2048)

    def test_no_warm_samples_in_cold_scores(self):
        for change in [dict(mode="warm"), dict(batch=3)]:
            with self.assertRaisesRegex(ValueError, "cold"):
                scorecard.score(dict(report(), **change))

    def test_each_desktop_engine_participates_in_silver(self):
        for engine in ("comet", "vixen"):
            with self.subTest(engine=engine):
                self.assertIn(engine, scorecard.FLEET)
                partial = report(scorecard.FLEET - {engine})
                self.assertIsNone(scorecard.score(partial)["silver"])
                data = report()
                hit = next(r for r in data["samples"] if r["engine"] == engine)
                hit.update(status="timeout", cpu=12)
                scores = scorecard.score(data)
                self.assertEqual(scores["silver"]["passed"], 1)
                self.assertEqual(scores["gold"]["passed"], 2)

    def test_partial_fleet(self):
        data = report(["cupid"])
        self.assertIsNone(scorecard.score(data)["silver"])
        self.assertIsNone(scorecard.score(data)["gold"])
        data["samples"].pop()
        with self.assertRaises(ValueError):
            scorecard.score(data)

    def test_pairing(self):
        base = report(["rudolph"])
        current = report(["rudolph"])
        current["samples"][0].update(status="wrong", rss_kib=999)
        change = scorecard.compare(base, current)["rudolph"]
        self.assertEqual(change["matched"], 1)
        self.assertEqual(change["lost"], ["a"])
        self.assertEqual(change["after"]["rss_kib"], 128)
        with self.assertRaises(ValueError):
            scorecard.compare(base, dict(current, manifest_sha="other"))
        current["samples"].append(current["samples"][0])
        with self.assertRaises(ValueError):
            scorecard.score(current)


class Allocations(TestCase):
    def test_one_process_only(self):
        import allocations
        sample = (b"Memory usage summary: heap total: 312, heap peak: 111, stack peak: 22\n"
                  b"\x1b[00;34m malloc|\x1b[0m 10 66 0\nrealloc| 2 45 0\n calloc| 3 2 0\n")
        self.assertEqual(allocations.parse(sample),
                         dict(native_bytes=312, native_peak_bytes=111, malloc=10,
                              realloc=2, calloc=3))
        for stderr in [b"", sample * 2, sample.split(b"calloc")[0]]:
            with self.assertRaises(ValueError):
                allocations.parse(stderr)
