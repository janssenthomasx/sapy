#!/usr/bin/env python3
"""Check builtin int(str) on the native SLA -> SA text route."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


# Unicode 15.0.0 PropList.txt, property White_Space (all 25 scalars).
WHITE_SPACE_15 = (
    *range(0x0009, 0x000E), 0x0020, 0x0085, 0x00A0, 0x1680,
    *range(0x2000, 0x200B), 0x2028, 0x2029, 0x202F, 0x205F, 0x3000,
)


def quote(text):
    # The shared source uses only PSA's supported string escapes.
    # Other characters, including VT/FF, are literal inside the quotes.
    escapes = {"\n": r"\n", "\r": r"\r", "\t": r"\t", '"': r'\"', "\\": r"\\"}
    return '"' + "".join(escapes.get(ch, ch) for ch in text) + '"'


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

    def evaluate_source(self, source, compile_only=False):
        with tempfile.TemporaryDirectory(prefix="psa-int-text-") as tmp:
            case = Path(tmp) / "case.psa"
            case.write_text(source, encoding="utf-8")

            def run(*argv):
                return subprocess.run(argv, cwd=tmp, capture_output=True, timeout=90)

            oracle = run(sys.executable, "-I", "-B", case.name)
            emit = run(self.psa, "--error-format=json", "emit", case.name)
            if compile_only:
                return oracle, emit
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

    def evaluate(self, text):
        # A variable selects the runtime converter, not literal folding.
        return self.evaluate_source(f"s = {quote(text)}\nprint(int(s))\n")

    def assert_literal_refusal(self, text, oracle_rc):
        oracle, emit = self.evaluate_source(f"print(int({quote(text)}))\n", compile_only=True)
        self.assertEqual(oracle.returncode, oracle_rc, oracle.stderr)
        self.assertEqual(emit.returncode, 1, emit.stderr)
        self.assertEqual(emit.stdout, b"")
        diag = json.loads(emit.stderr)
        self.assertEqual(diag["code"], "PSA-E2009", diag)
        self.assertIn("ASCII digits", diag["hint"], diag)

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
        for text in ("１２", "١٢", "𝟙𝟚"):
            with self.subTest(text=text):
                oracle, candidate = self.evaluate(text)
                self.assertEqual(oracle.returncode, 0, oracle.stderr)
                self.assertEqual(oracle.stdout, b"12\n")
                self.assert_parse_refusal(candidate)
                self.assert_literal_refusal(text, oracle_rc=0)

    def test_outer_white_space_matches_for_all_25_scalars(self):
        texts = [chr(cp) + "+00_42" + chr(cp) for cp in WHITE_SPACE_15]
        texts.append("\u00a0-9_223_372_036_854_775_809\u3000")
        # Small functions keep the generated native program compact.
        source = []
        for start in range(0, len(texts), 5):
            source.append(f"def check_{start}():\n")
            for text in texts[start : start + 5]:
                token = quote(text)
                source.extend((f"    s = {token}\n", "    print(int(s))\n",
                               f"    print(int({token}))\n"))
            source.append(f"\ncheck_{start}()\n\n")
        oracle, candidate = self.evaluate_source("".join(source))
        self.assertEqual(oracle.returncode, 0, oracle.stderr)
        self.assertEqual(candidate.returncode, 0, candidate.stderr)
        self.assertEqual(candidate.stdout, oracle.stdout)
        self.assertEqual(len(oracle.stdout.splitlines()), 2 * len(texts))
        self.assertEqual(candidate.stderr, oracle.stderr)

    def test_outer_pad_does_not_widen_digit_or_sign_grammar(self):
        for text in ("+\u00a012", "1\u20092", "1_\u20092", "12_\u3000",
                     "\x1c42", "\u180e42", "\u200b42", "²", "−42"):
            with self.subTest(text=text):
                oracle, candidate = self.evaluate(text)
                self.assertEqual(oracle.returncode, 1, oracle.stderr)
                self.assertRegex(oracle.stderr, rb"(?m)^ValueError:")
                self.assert_parse_refusal(candidate)
                self.assert_literal_refusal(text, oracle_rc=1)


if __name__ == "__main__":
    unittest.main()
