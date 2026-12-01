# DIAG-BLOCK3-RESULT — psa 结构化诊断 · 第 3 块第 1 切片（emit 阶段列号）

日期：2026-12-01。树：/media/vdb/sapy-tails，分支 `diag-block3`
（基线 018386d = sapy main，块 2 已落地）。未推远端，待主会话落地。
普查全文见 DIAG-BLOCK3-CENSUS.md（同目录）。

## 1. 范围与结论

块 3 遗留 #1：emit 阶段多数诊断 site 只有行、没有列。本切片：
普查全部 524 个「构造时列缺失」点位，修复其中 **364** 个
（emit 主通道 363 + use-after-del 构造 1 组），其余 160 个逐组
登记理由保留（CENSUS §3）。两个 gen_registry / psa-std 负例
harness 事项不在本切片范围，未碰。

## 2. 改动

- `crates/psa-cli/src/emit.rs`：
  - `Ctx` 新增 `diag_anchor` 字段（诊断专用、与源图 `anchor` 分离，
    segment/Precision 零影响），随 `save_anchor`/`restore_anchor`
    一并保存恢复；`emit_stmt` 置语句 anchor，`emit_expr` 遇自带
    span 的表达式（Name/Call/Index/Attr）时细化。
  - 新增 `eerr_ctx(ctx, line, msg)`：同行 + 非 synthetic + col ≥ 1
    守卫下才给诊断填列；363 个带 ctx 的 `eerr` 构造点转换至此
    （编译全过、零回退，警告数 18 = 基线 18）。
  - `check_not_deleted` / `deleted` 存储改存 anchor（见 CENSUS §2.2）。
- `crates/psa-cli/src/diag.rs`：`Diagnostic::use_after_del` 改收
  完整 `Site` 对（与 use_after_move 同形）。
- `crates/psa-cli/tests-diag/`：harness 的 site-spec 扩展可选
  `line:col:role` 三段式（两段式旧格式不变）；cases.txt 为 9 个
  emit 负例钉死列（use_after_move 3:7/2:6、use_after_del 3:7/2:1、
  missing_arg 4:7、unknown_kwarg 4:7、multi_value 4:7、
  nonliteral_default 7:7、undefined_var 1:7、dyn_rebind 7:1、
  powexp 2:1）。missing_arg_positional 保持行级钉法（列仍 null，
  理由在 CENSUS §3）。另以改错一处钉法（1:9）实测 harness 的列
  断言确实会 FAIL，非空转。

## 3. 门禁（rustup cargo 1.94.0）

- `cargo test -p psa-cli`：**26/26 PASS**。
- `tests-diag/run_tests.sh`：**ALL PASS（74 checks）**（列钉法已生效）。
- `psa-std/check_panic_codes.py`：**PASS**。
- 人读格式抽查：`error[PSA-E1021] ... :1:7` + 源码行 + caret 指向
  `nope`，与 JSON 同源同值。

## 4. 剩余（下一切片候选，按 CENSUS §3）

- parse 阶段 `perr` 65 点穿线（chain_call 为钉死实证）；
- emit 无 ctx 帮手 79 点的 span-threading（E3010 在此组）；
- lexer `err` 7 点、main import 点位 7 点、程序级 def/class 3 点。
