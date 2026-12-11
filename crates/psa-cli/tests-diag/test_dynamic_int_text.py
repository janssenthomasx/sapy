#!/usr/bin/env python3
"""Check runtime int(str) refusals on the native SLA -> SA text route."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


class DynamicIntText(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tools = []
        for key, fallback in (("PSA", "psa"), ("SLA_EXE", "sla"), ("SA_EXE", "sa")):
            path = shutil.which(os.environ.get(key, fallback))
            if path is None:
                raise RuntimeError(f"set {key} to a compatible executable")
            tools.append(str(Path(path).resolve()))
        cls.psa, cls.sla, cls.sa = tools

    def evaluate(self, text):
        # Use the identical source on both sides. A variable forces the
        # runtime converter rather than the compiler's literal folding.
        source = "s = " + json.dumps(text, ensure_ascii=False) + "\nprint(int(s))\n"
        with tempfile.TemporaryDirectory(prefix="psa-int-text-") as tmp:
            case = Path(tmp) / "case.psa"
            case.write_text(source, encoding="utf-8")

            def run(*argv):
                return subprocess.run(argv, cwd=tmp, capture_output=True, timeout=90)

            oracle = run(sys.executable, "-I", "-B", case.name)
            emit = run(self.psa, "emit", case.name)
            self.assertEqual(emit.returncode, 0, emit.stderr)
            (case.parent / "case.sla").write_bytes(emit.stdout)
            for args in (
                (self.sla, "check", "case.sla"),
                (self.sla, "build", "case.sla", "--out", "case.sa"),
                (self.sa, "check", "case.sa"),
                (self.sa, "build-exe", "case.sa", "--no-incremental", "-o", "case-bin"),
            ):
                result = run(*args)
                self.assertEqual(result.returncode, 0, (args, result.stderr))
            return oracle, run("./case-bin")

    def assert_parse_refusal(self, result):
        self.assertGreater(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, b"")
        self.assertRegex(result.stderr, rb"(?m)^PANIC: code=77079\s*$")

    def test_malformed_ascii_agrees_on_refusal(self):
        for text in ("1__2", "_12", "12_", "1_ 2", "+ 2", "0x10", " \t\n", "9_223_372_036_854_775_808_"):
            with self.subTest(text=text):
                oracle, candidate = self.evaluate(text)
                self.assertEqual(oracle.returncode, 1, oracle.stderr)
                self.assertEqual(oracle.stdout, b"")
                self.assertRegex(oracle.stderr, rb"(?m)^ValueError:")
                self.assert_parse_refusal(candidate)

    def test_unicode_decimal_digits_are_a_loud_profile_difference(self):
        oracle, candidate = self.evaluate("１２")
        self.assertEqual(oracle.returncode, 0, oracle.stderr)
        self.assertEqual(oracle.stdout, b"12\n")
        self.assert_parse_refusal(candidate)


if __name__ == "__main__":
    unittest.main()
