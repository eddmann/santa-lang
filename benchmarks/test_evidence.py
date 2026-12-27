"""Reject incomplete evidence even when all five engines agree on a subset."""
import unittest
from pathlib import Path

# The optional implementer packet has no engine checkout.
if (Path(__file__).resolve().parents[1] / "implementations/engines.json").exists():
    import site_results
else:
    site_results = None


@unittest.skipUnless(site_results, "requires engine registry")
class Evidence(unittest.TestCase):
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
                        dict(engine="olive"), dict(library_mode="optimized"),
                        dict(implementation_revision="d" * 40), dict(inconclusive=["y"]),
                        dict(runtime_sha256={"implementations/donner/santa": "a" * 64}),
                        dict(runtime_sha256={k: "e" * 64 for k in runtime})):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                verify(**changes)

    def test_launcher_alone_does_not_identify_core_and_transport(self):
        for engine in ("cupid", "rudolph", "dancer"):
            path = "implementations/" + engine + "/" + site_results.ENGINES[engine]["binary"]
            with self.subTest(engine=engine), self.assertRaises(ValueError):
                site_results.validate_payload(engine, {path: "b" * 64})
