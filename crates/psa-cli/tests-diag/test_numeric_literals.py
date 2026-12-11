#!/usr/bin/env python3
"""Differential frontend checks; run with PSA pointing to a built CLI."""
import ast
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


class NumericLiterals(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        executable = shutil.which(os.environ.get("PSA", "psa"))
        if executable is None:
            raise RuntimeError("set PSA to a built psa executable")
        cls.psa = str(Path(executable).resolve())

    def emit(self, source):
        with tempfile.TemporaryDirectory(prefix="psa-numeric-") as tmp:
            path = Path(tmp) / "case.psa"
            path.write_text(source, encoding="utf-8")
            return subprocess.run(
                [self.psa, "--error-format=json", "emit", path.name],
                cwd=tmp, capture_output=True, timeout=30,
            )

    def assert_diagnostic(self, result, code):
        self.assertEqual(result.returncode, 1, result)
        self.assertEqual(result.stdout, b"")
        diagnostic = json.loads(result.stderr)
        self.assertEqual(diagnostic["code"], code, diagnostic)
        self.assertTrue(diagnostic["hint"], diagnostic)
        return diagnostic

    def test_bad_separator_reports_the_underscore(self):
        for spelling in (
            "1__2", "12_", "0x__FF", "0o7_", "0b1__0",
            "1_.5", "1._5", "1.2__5", "1.25_", "1_e3",
            "1e+_2", "1e2_", "1e2__3",
        ):
            with self.subTest(spelling=spelling):
                source = f'print("é", {spelling})\n'
                with self.assertRaises(SyntaxError):
                    compile(source, "oracle.py", "exec")
                diag = self.assert_diagnostic(self.emit(source), "PSA-L033")
                self.assertEqual(diag["kind"], "lex")
                site, = diag["sites"]
                self.assertEqual(site["role"], "offending-token")
                self.assertEqual(site["line"], 1)
                self.assertEqual(site["col"], source.index("_") + 1)

    def test_nonzero_decimal_leading_zeros_are_not_octal(self):
        for spelling in ("001", "0_1", "0_0_1"):
            with self.subTest(spelling=spelling):
                source = f"print({spelling})\n"
                with self.assertRaises(SyntaxError):
                    compile(source, "oracle.py", "exec")
                self.assert_diagnostic(self.emit(source), "PSA-L034")

    def test_legal_spelling_lowers_like_its_cpython_value(self):
        for spelling in (
            "1_2", "0_0", "00_0.1", "12_345", "0x_FF", "0xCA_FE",
            "0o_17", "0b_10_01", "9_223_372_036_854_775_808",
            "0x8_0000_0000_0000_0000", "1_2.5_625", "1e1_0",
            "12.5_0e-0_2",
        ):
            with self.subTest(spelling=spelling):
                # The reference value is computed by Python, not copied
                # from a PSA output. Compare frontend artifacts only here;
                # the companion native fixture compares observable bytes.
                canonical = repr(ast.literal_eval(spelling))
                got = self.emit(f"print({spelling})\n")
                ref = self.emit(f"print({canonical})\n")
                self.assertEqual(got.returncode, 0, got.stderr)
                self.assertEqual(ref.returncode, 0, ref.stderr)
                self.assertEqual(got.stderr, b"")
                self.assertEqual(got.stdout, ref.stdout)

    def test_bad_int_text_is_not_normalized(self):
        for spelling in ("1__2", "12_", "_12", "+_12", "_"):
            with self.subTest(spelling=spelling):
                with self.assertRaises(ValueError):
                    int(spelling)
                self.assert_diagnostic(
                    self.emit(f"print(int({spelling!r}))\n"), "PSA-E2009"
                )
        # A valid ASCII separator remains supported.
        self.assertEqual(int("1_2"), 12)
        self.assertEqual(self.emit('print(int("1_2"))\n').returncode, 0)

    def test_unsupported_unicode_is_not_blamed_on_cpython(self):
        self.assertEqual(int("１２"), 12)
        diag = self.assert_diagnostic(
            self.emit('print(int("１２"))\n'), "PSA-E2009"
        )
        self.assertNotIn("CPython", diag["message"])
        self.assertIn("ASCII", diag["hint"])


if __name__ == "__main__":
    unittest.main()
