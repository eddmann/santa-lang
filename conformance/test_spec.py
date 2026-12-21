"""Distribution integrity beyond the protocol-level checks."""

import unittest
from collections import Counter

import catalog
import run


class Specification(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.rows = run.validate()
        cls.text = (catalog.ROOT / "docs/lang.txt").read_text(encoding="utf8")

    def test_reference_inventory(self):
        table = catalog.check(self.text)
        self.assertEqual(
            {k for k, v in table.items() if v["implementation"] == "service"},
            catalog.SERVICES,
        )
        self.assertEqual(len(table) - len(catalog.SERVICES), 64)
        self.assertEqual(table["zip"]["rest"]["accept"], ["Sequence"])
        self.assertEqual(table["unfold"]["parameters"][1]["accept"], ["Function"])
        self.assertEqual(table["by"]["parameters"][0]["accept"], ["Integer"])
        for name in ("min", "max", "union", "intersection"):
            self.assertEqual(table[name]["rest"]["accept"], ["Value"])

    def test_test_groups(self):
        groups = Counter(run.group(c) for c in self.rows)
        self.assertEqual(set(groups), set(run.GROUPS))
        for c in self.rows:
            if c["id"].startswith(("library.", "invalid.")):
                self.assertEqual(run.group(c), "library")
            if c["id"].startswith("runtime."):
                self.assertEqual(run.group(c), "runtime")

    def test_public_examples(self):
        cases = {c["id"]: c["source"] for c in self.rows}
        for prefix in ("library.", "invalid."):
            self.assertEqual(
                {k.removeprefix(prefix) for k in cases if k.startswith(prefix)},
                set(catalog.build(self.text)),
            )
        self.assertIn("sort(>)", cases["fixture.calories"])

    def test_catalog_derives_signatures(self):
        with self.assertRaisesRegex(ValueError, "stale library"):
            catalog.check(self.text.replace("unfold(seed, f)", "unfold(f, seed)"))
