"""Regression tests for scope and proof evidence, independent of Lean compilation."""
import unittest

import corpus
import model


class Scope(unittest.TestCase):
    def compare(self, ast, scope="single-file", pulls=0):
        cases = [{"id": key, "expect": {"value": "42"}} for key in ("control", "agg.fold")]
        trees = {"control": {"ast": '["value",42]'}, "agg.fold": {"ast": ast}}
        results = [{"value": "42"}, {"unsupported": "imports", "pulls": pulls}]
        return corpus.compare(cases, trees, results, 2048, scope)

    def test_in_scope_exclusion_fails_even_with_a_passing_control(self):
        for ast in ('["call",["name","fold"],[]]',
                    '["list",[["value","import"],["value","./file.santa"]]]'):
            report = self.compare(ast)
            self.assertEqual(report["counts"], {"lean_pass": 1, "lean_inconclusive": 1})
            self.assertFalse(corpus.successful(report))

    def test_imports_must_be_rejected_before_execution(self):
        ast = '["if",null,["value",false],["import","./file.santa"],["value",42]]'
        report = self.compare(ast)
        self.assertEqual(report["counts"], {"lean_pass": 1, "lean_excluded": 1})
        self.assertTrue(corpus.successful(report))
        self.assertFalse(corpus.successful(self.compare(ast, "all")))
        self.assertFalse(corpus.successful(self.compare(ast, pulls=1)))
        del report["results"]["control"]
        self.assertFalse(corpus.successful(report))

    def test_only_listed_limits_are_allowed(self):
        cases = [{"id": key, "expect": {"value": "42"}} for key in ("control", "deep", "large")]
        trees = {key: {"ast": '["value",42]'} for key in ("control", "deep", "large")}
        limits = {"deep": {"inconclusive": "depth", "run": True, "reason": "deep"},
                  "large": {"inconclusive": "memory", "run": False, "reason": "large"}}
        done, stuck = {"value": "42"}, {"inconclusive": "depth"}

        def report(results, limits=limits):
            return corpus.compare(cases, trees, results, 2048, "single-file", limits)

        listed = report([done, stuck])
        self.assertEqual(listed["counts"], {"lean_pass": 1, "lean_limited": 2})
        self.assertTrue(corpus.successful(listed))
        self.assertFalse(corpus.successful(report([done, done])))
        self.assertFalse(corpus.successful(report([done, stuck, done], {})))

    def test_proof_check_rejects_unknown_axioms_and_missing_reports(self):
        with self.assertRaises(SystemExit):
            model.check_axioms("LazyFusion", "'Santa.lazyFusion' depends on axioms: [unchecked]")
        with self.assertRaises(SystemExit):
            model.check_axioms("LazyFusion", "")


if __name__ == "__main__":
    unittest.main()
