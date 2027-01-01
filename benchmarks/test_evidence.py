"""Reject incomplete evidence even when all engines agree on a subset."""
import json
import tempfile
import unittest
from pathlib import Path

# The optional implementer packet has no engine checkout.
if (Path(__file__).resolve().parents[1] / "implementations/engines.json").exists():
    import site_results
    import candidate
else:
    site_results = None


@unittest.skipUnless(site_results, "requires engine registry")
class Evidence(unittest.TestCase):
    def test_published_fleet(self):
        import scorecard
        measured = {"cupid", "dancer", "rudolph", "donner", "prancer", "comet", "vixen"}
        self.assertEqual(scorecard.FLEET, measured)
        self.assertEqual(set(site_results.ENGINES), measured)

    def test_historical_beam_paths_only_accepted_on_measured_revision(self):
        old = {p.replace("implementations/prancer/", "implementations/olive/"): "a" * 64
               for p in site_results.required_payload("prancer")}
        site_results.validate_payload("prancer", old, revision="869920fe166d011c260c272118c0d9b09c42da4b")
        for revision in (None, "b" * 40):
            with self.subTest(revision=revision), self.assertRaises(ValueError):
                site_results.validate_payload("prancer", old, revision=revision)

    def test_snapshot_identity(self):
        runtime = dict.fromkeys(site_results.required_payload("donner"), "a" * 64)
        report = dict(results={"x": None, "y": None}, inconclusive=[], engine="donner",
                      implementation_revision="c" * 40, library_mode="source",
                      runtime_sha256=runtime)

        def verify(**changes):
            return site_results.require_passes(
                {**report, **changes}, "donner", "source", "c" * 40, {"x", "y"}, runtime
            )

        self.assertEqual(verify(), runtime)
        for changes in (dict(results={"x": None}), dict(results={"x": None, "y": "error"}),
                        dict(engine="prancer"), dict(library_mode="optimized"),
                        dict(implementation_revision="d" * 40), dict(inconclusive=["y"]),
                        dict(runtime_sha256={"implementations/donner/santa": "a" * 64}),
                        dict(runtime_sha256={k: "e" * 64 for k in runtime})):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                verify(**changes)

    def test_launcher_alone_does_not_identify_core_and_transport(self):
        for engine, config in site_results.REGISTRY.items():
            path = "implementations/" + engine + "/" + config["binary"]
            with self.subTest(engine=engine), self.assertRaises(ValueError):
                site_results.validate_payload(engine, {path: "b" * 64})

    def test_runtime_payloads_are_identified(self):
        for engine, name in [("comet", "build/comet"), ("vixen", "build/santa"),
                             ("blitzen", "compiled/main_rkt.zo"), ("dasher", "build/santa-core"),
                             ("dasher", "build/dasher.wasm"), ("dasher", "build/standard.santa"),
                             ("dasher", "build/arguments.txt"), ("dasher", "host/bridge.js"),
                             ("dasher", "host/cli.cjs"), ("dasher", "host/main.cjs")]:
            runtime = dict.fromkeys(site_results.required_payload(engine), "b" * 64)
            site_results.validate_payload(engine, runtime)
            del runtime[f"implementations/{engine}/{name}"]
            with self.assertRaises(ValueError):
                site_results.validate_payload(engine, runtime)

    def test_candidate_uses_only_common_fast_programs_for_medians(self):
        def rows(engine, status):
            data = dict(mode="cold", repeat=1, budget=12, launcher_sha={engine: "build"},
                        manifest_sha="manifest", samples=[
                            dict(case="a", engine=engine, trial=1, cpu=1.5, wall=3, rss_kib=2048,
                                 status="ok", raw="secret"),
                            dict(case="b", engine=engine, trial=1, cpu=2, wall=4, rss_kib=4096,
                                 status=status)])
            for cases, checksum, binary in (({"a"}, "manifest", "build"), ({"a", "b"}, "changed", "build"),
                                            ({"a", "b"}, "manifest", "changed")):
                with self.assertRaises(ValueError):
                    candidate.public_rows(data, engine, cases, checksum, binary)
            return candidate.public_rows(data, engine, {"a", "b"}, "manifest", "build")

        reports = {"dancer": rows("dancer", "ok"), "comet": rows("comet", "timeout")}
        self.assertNotIn("secret", json.dumps(reports))
        result = candidate.summary(reports)
        self.assertEqual(result["shared"], 1)
        self.assertEqual(result["engines"]["dancer"]["ok"], 2)
        self.assertEqual(result["engines"]["comet"]["timeout"], 1)
        self.assertEqual(result["engines"]["dancer"]["cpu_ms"], 1500)
        self.assertEqual(result["engines"]["dancer"]["rss_mib"], 2)

    def test_extra_rows_have_no_private_fields_or_scored_puzzles(self):
        data = dict(repeat=1, budget=12, launcher_sha=dict.fromkeys(site_results.ENGINES, "build"),
                    samples=[dict(case=k, engine=e, trial=1, cpu=12, wall=14, rss_kib=123,
                                  status="timeout", answer="private", path="/private")
                             for k in ["aoc2015_day04", "aoc2016_day05"] for e in site_results.ENGINES])
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "measurements.json"
            path.write_text(json.dumps(data))
            rows = site_results.extra(path)
            self.assertEqual(len(rows), 2 * len(site_results.ENGINES))
            self.assertNotIn("private", json.dumps(rows))
            data["samples"][0]["case"] = "aoc2015_day01"
            path.write_text(json.dumps(data))
            with self.assertRaises(ValueError):
                site_results.extra(path)
