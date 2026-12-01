# DIAG-BLOCK3-SLICE3B-RESULT — emit_program_with_map 程序级 3 点带列

日期：2026-12-02。分支 diag-block3-slice3b，基线 main 36e9b62（3a 已落地）。
范围：DIAG-BLOCK3-SLICE3-FRAME.md 批 3b（census §3 程序级 3 点）。

## 改动（crates/psa-cli/src/emit.rs，emit_program_with_map 内）

三点均由 eerr(line, ...) 改 eerr_at(Some(f.anchor), ...)：Func.line
本即镜像 anchor.line（ast.rs P0a 约定），行号不变、列由 anchor 给出，
synthetic / 无列 anchor 由 eerr_at 守卫保持无列，绝不编造。

- duplicate function definition（f.anchor）
- async generator function not supported（f.anchor）
- method may not be a generator or async（d.anchor）

## 验证

- cargo build 通过；tests-diag ALL PASS（77 checks）。
- 运行时 JSON 实测（修复后；基线同点位 col 均为 null）：
  duplicate def 3:1（第二个 def）、async generator 1:1、
  generator method 2:5（缩进 def，列精确）。

块 3 总账：已清 384 + 3 = 387 / 524，保留 137（3c 65 + 3d 61 +
3e 7 + 永久保留 4）。
