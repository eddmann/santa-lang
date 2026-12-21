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
        self.assertEqual(len(table) - len(catalog.SERVICES), 65)
        self.assertEqual(len(catalog.SERVICES), 14)
        self.assertEqual(table["unfold"]["rest"]["maximum"], 1)
        self.assertEqual(table["zip"]["rest"]["accept"], ["Sequence"])
        self.assertEqual(table["unfold"]["parameters"][1]["accept"], ["Function"])
        self.assertEqual(table["by"]["parameters"][0]["accept"], ["Integer"])
        for name in ("min", "max", "union", "intersection"):
            self.assertEqual(table[name]["rest"]["accept"], ["Value"])

    def test_sequence_matrix(self):
        counts = Counter(c["id"].split(".")[0] for c in self.rows)
        self.assertEqual(counts["positions"], 840)
        self.assertEqual(counts["ceilings"], 608)
        examples = {
            c["id"]: c["expect"]["value"]
            for c in self.rows
            if c["id"].startswith(("positions.", "ceilings."))
        }
        self.assertEqual(
            examples["positions.stream_bind_2_1_2"], "[nil, [], nil, false]"
        )
        self.assertEqual(examples["positions.stream_match_2_1_2"], "false")
        self.assertEqual(examples["ceilings.chunk_7_3_2"], "[3, 2, 2]")

    def test_standard_environment(self):
        names = set(catalog.build(self.text))
        self.assertTrue(
            {
                "seq",
                "bound",
                "uncons",
                "into",
                "transform",
                "lazy?",
                "breakable",
                "require",
            }
            <= names
        )
        self.assertTrue({"fold_s", "update_d"}.isdisjoint(names))
        section = self.text.split("### 8.3 ")[1].split("## 9.")[0]
        for name in catalog.SERVICES:
            self.assertIn(f"`{name}`", section)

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
            catalog.check(self.text.replace("unfold(seed, f,", "unfold(f, seed,"))
