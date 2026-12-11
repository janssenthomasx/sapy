#!/usr/bin/env python3
"""Exercise the actual runner with controlled, binary-safe fake tools."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


RUNNER = Path(__file__).resolve().with_name("run_e2e_err.sh")
FIXTURE = "t_base64"
FAKE_TOOL = """#!/usr/bin/env python3
import os
from pathlib import Path
import sys

tool = Path(sys.argv[0]).name
mode = os.environ["RUNNER_TEST_MODE"]
if tool == "oracle":
    assert sys.argv[1:] == ["-I", "-B", "./t_base64.py"]
    assert Path(sys.argv[-1]).is_file()
    sys.stdout.buffer.write(b"same\\x00\\n")
    sys.stderr.buffer.write(b"notice\\n")
    sys.exit(6 if mode == "oracle" else 0)
if tool == "psa":
    assert sys.argv[1:] == ["emit", "./t_base64.psa"]
    assert Path(sys.argv[-1]).is_file()
    if mode != "emptyemit":
        print("SLA fixture")
    sys.exit(9 if mode == "emit" else 0)
if tool == "sla":
    assert sys.argv[1:3] == ["build", "./t_base64.sla"]
    assert Path(sys.argv[2]).read_text() == "SLA fixture\\n"
    assert sys.argv[3] == "--out"
    Path(sys.argv[4]).write_text("SA fixture\\n")
    sys.exit(8 if mode == "lower" else 0)
assert tool == "sa" and sys.argv[1] == "build-exe" and sys.argv[3] == "-o"
expected = "SA fixture\\n" if os.environ.get("SLA") else "SLA fixture\\n"
assert Path(sys.argv[2]).read_text() == expected
if mode == "build":
    sys.exit(3)
if mode != "noexe":
    p = Path(sys.argv[4])
    out = b"other\\x00\\n" if mode in {"stdout", "both"} else b"same\\x00\\n"
    err = b"other notice\\n" if mode in {"stderr", "both"} else b"notice\\n"
    code = 7 if mode == "run" else 0
    p.write_text(
        "#!/usr/bin/env python3\\nimport sys\\n"
        f"sys.stdout.buffer.write({out!r})\\n"
        f"sys.stderr.buffer.write({err!r})\\n"
        f"sys.exit({code})\\n"
    )
    p.chmod(0o700)
"""


class RunnerTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="psa runner-")
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        self.env = dict(os.environ, TMPDIR=str(self.tmp))
        self.env.pop("SLA", None)
        for variable, tool in (("PSA", "psa"), ("SA", "sa"), ("PYTHON", "oracle"), ("SLA", "sla")):
            path = self.tmp / tool
            path.write_text(FAKE_TOOL, encoding="utf-8")
            path.chmod(0o700)
            if variable != "SLA":
                # Check that relative paths survive the runner's cd.
                self.env[variable] = f"./{tool}"

    def run_fixture(self, mode="match", standalone=False):
        env = dict(self.env, RUNNER_TEST_MODE=mode)
        if standalone:
            env["SLA"] = "./sla"
        before = set(self.tmp.iterdir())
        result = subprocess.run(
            ["bash", str(RUNNER), FIXTURE], env=env, cwd=self.tmp,
            capture_output=True, timeout=20,
        )
        created, = set(self.tmp.iterdir()) - before
        self.assertTrue(created.is_dir(), result)
        return result, created

    def test_match_then_mismatches_use_fresh_directories(self):
        result, first = self.run_fixture()
        self.assertEqual(result.returncode, 0, result)
        self.assertIn(b" PASS", result.stdout)
        self.assertEqual((first / "got.out").read_bytes(), b"same\x00\n")
        self.assertEqual((first / "got.rc").read_text(), "0\n")
        for mode in ("stdout", "stderr", "both"):
            with self.subTest(mode=mode):
                result, case = self.run_fixture(mode)
                self.assertEqual(result.returncode, 1, result)
                self.assertIn(b"FAIL: output differs from CPython", result.stderr)
                self.assertNotEqual(case, first)
                self.assertEqual(bool((case / "diff.out").read_bytes()), mode != "stderr")
                self.assertEqual(bool((case / "diff.err").read_bytes()), mode != "stdout")

    def test_oracle_failure_does_not_continue_to_emit(self):
        result, case = self.run_fixture("oracle")
        self.assertEqual(result.returncode, 1, result)
        self.assertIn(b"ORACLE-FAIL: CPython exited 6", result.stderr)
        self.assertEqual((case / "expected.rc").read_text(), "6\n")
        self.assertFalse((case / "emit.rc").exists())

    def test_pipeline_stage_failures(self):
        for mode, token, status_file, code in (
            ("emit", b"EMIT-FAIL", "emit.rc", "9"),
            ("emptyemit", b"missing SLA artifact", "emit.rc", "0"),
            ("lower", b"LOWER-FAIL", "lower.rc", "8"),
            ("build", b"BUILD-FAIL", "build.rc", "3"),
            ("noexe", b"no executable produced", "build.rc", "0"),
            ("run", b"RUN-FAIL", "got.rc", "7"),
        ):
            with self.subTest(mode=mode):
                result, case = self.run_fixture(mode, standalone=mode == "lower")
                self.assertEqual(result.returncode, 1, result)
                self.assertIn(token, result.stderr)
                self.assertEqual((case / status_file).read_text(), code + "\n")

    def test_optional_standalone_sla_route(self):
        result, case = self.run_fixture(standalone=True)
        self.assertEqual(result.returncode, 0, result)
        self.assertEqual((case / "lower.rc").read_text(), "0\n")
        self.assertEqual((case / "t_base64.sa").read_text(), "SA fixture\n")


if __name__ == "__main__":
    unittest.main()
