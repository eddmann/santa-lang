"""Distribution integrity beyond the protocol-level checks."""

import re
import unittest
from collections import Counter

import catalog
import grammar
import run


class Specification(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.rows = run.validate()
        cls.text = (catalog.ROOT / "language/specification.md").read_text(encoding="utf8")

    def test_suite_revision(self):
        self.assertIn(f"Edition 2.0 · Conformance suite {run.SUITE_REVISION}", self.text)

    def test_style_examples(self):
        language = catalog.ROOT / "language"
        recognizer = grammar.Grammar((language / "grammar.ebnf").read_text(encoding="utf-8"))
        for name in ("writing.md", "formatting.md", "decisions.md"):
            text = (language / name).read_text(encoding="utf-8")
            examples = re.findall(r"^```santa\n(.*?)^```$", text, re.MULTILINE | re.DOTALL)
            self.assertTrue(examples, name)
            for index, source in enumerate(examples, 1):
                with self.subTest(document=name, example=index):
                    recognizer.check(source, f"{name} example {index}")

    def test_reference_inventory(self):
        table = catalog.check(self.text)
        self.assertEqual(
            {k for k, v in table.items() if v["implementation"] == "service"},
            catalog.SERVICES,
        )
        self.assertEqual(len(table) - len(catalog.SERVICES), 72)
        self.assertEqual(len(catalog.SERVICES), 13)
        self.assertNotIn("rest", table["unfold"])
        self.assertEqual(table["limit"]["parameters"][1]["accept"], ["Iterable"])
        self.assertEqual(table["zip"]["rest"]["accept"], ["Sequence"])
        self.assertEqual(table["unfold"]["parameters"][1]["accept"], ["Function"])
        self.assertEqual(table["by"]["parameters"][0]["accept"], ["Integer"])
        for name in ("min", "max", "union", "intersection"):
            self.assertEqual(table[name]["rest"]["accept"], ["Value"])

    def test_sequence_matrix(self):
        counts = Counter(c["id"].split(".")[0] for c in self.rows)
        self.assertEqual(counts["positions"], 840)
        self.assertEqual(counts["lengths"], 608)
        examples = {
            c["id"]: c["expect"]["value"]
            for c in self.rows
            if c["id"].startswith(("positions.", "lengths."))
        }
        self.assertEqual(
            examples["positions.stream_bind_2_1_2"], "[nil, [], nil, false]"
        )
        self.assertEqual(examples["positions.stream_match_2_1_2"], "false")
        self.assertEqual(examples["lengths.chunk_7_3_2"], "[2, 2]")

    def test_standard_environment(self):
        names = set(catalog.build(self.text))
        self.assertTrue(
            {
                "seq",
                "limit",
                "iterable?",
                "number?",
                "positional?",
                "sequence?",
                "collection?",
                "uncons",
                "into",
                "transform",
                "lazy?",
                "breakable",
                "require",
            }
            <= names
        )
        self.assertTrue({"fold_s", "update_d", "bound"}.isdisjoint(names))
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
            catalog.check(self.text.replace("unfold(seed, f)", "unfold(f, seed)"))
