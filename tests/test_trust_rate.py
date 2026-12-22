"""Offline tests for tools/trust_rate.py, run by tests/cases/x17.json."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from trust_rate import classify, report, replace_table, reviews


class TrustRate(unittest.TestCase):
    def test_old_reviews(self):
        self.assertEqual(classify("## kei review\nNothing needs a human"), (None, set()))
        body = """<!-- needs-approval: public_contract capability -->
### Read these
1. **Contract changed**: `a`
2. **Helper changed under contracts that do not decide the outcome**: `b`
- **R3** Some other change: `c`
"""
        self.assertEqual(classify(body), (None, {
            "contract_changed", "capability_added", "helper_open", "read_item"}))
        self.assertEqual(classify("### Read these\n"), (None, {"read_item"}))

    def test_x15_title_with_a_colon(self):
        body = "### Read these\r\n- **R1** New function: read its contract: `inc` in `lib` (proved)"
        self.assertEqual(classify(body), (None, {"contract_added"}))

    def test_level_wins_and_structured_reasons_supersede_prose(self):
        self.assertEqual(classify("<!-- review-level: strict -->"), ("strict", {"unknown"}))
        self.assertEqual(classify("<!-- review-level: trust -->\n### Read these"), ("trust", set()))
        body = """<!-- review-level: normal -->
<!-- trust-blockers: uncovered_file ci ci -->
<!-- needs-approval: ci -->
### Read these
"""
        self.assertEqual(classify(body), ("normal", {"ci", "uncovered_file"}))
        self.assertEqual(classify("<!-- review-level: normal -->\n**Review level: normal**: ... Why: files no proof covers: a."),
                         ("normal", {"uncovered_file"}))

    def test_latest_bot_review_per_merged_pr(self):
        def comment(number, updated, body, login="github-actions[bot]"):
            return dict(issue_url=f"https://api.github.com/repos/o/r/issues/{number}",
                        user=dict(login=login), updated_at=updated, id=number, body=body)
        marker = "<!-- kei-review -->\n"
        ok = marker + "<!-- review-level: trust -->"
        old = marker + "<!-- needs-approval: ci ci -->"
        data = reviews({1, 2, 3}, [comment(1, "b", ok), comment(1, "a", old),
                                    comment(2, "a", old), comment(2, "b", ok, "other"),
                                    comment(3, "a", "quoted " + ok), comment(4, "a", ok)])
        self.assertEqual(data, {1: ("trust", set()), 2: (None, {"ci"})})
        doc, table = report({1, 2, 3}, data)
        self.assertIn("1/1 (100.0%)", table)
        self.assertIn("0/1 (0.0%)", table)
        self.assertIn("Estimated", table)
        self.assertIn("| `ci` | 0 | 1 |", table)
        self.assertIn("Excluded 1", doc)
        self.assertIn(table, doc)
        self.assertNotIn("0.0%", report(set(), {})[1])

    def test_replace_only_the_table(self):
        s = "before\n<!-- trust-rate:begin -->\nold\n<!-- trust-rate:end -->\nafter\n"
        self.assertEqual(replace_table(s, "new"), s.replace("old", "new"))
        with self.assertRaises(ValueError):
            replace_table("no markers", "new")


if __name__ == "__main__":
    unittest.main()
