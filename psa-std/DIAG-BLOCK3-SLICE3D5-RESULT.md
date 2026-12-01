# DIAG-BLOCK3-SLICE3D5-RESULT — 3d 第五族：值码/binop 帮手 ctx 穿线 23 点带列 + 2 点保留

日期：2026-12-02。分支 diag-block3-slice3d5，基线 main 546f667（3d-iv 已落地）。
至此 3d 全部 62 点处置完毕（60 带列 + 内部不变量保留 2，
另 convert_scope 1 点已于 3d-ii 保留）。

## 改动（crates/psa-cli/src/emit.rs）

box_code / unbox_code / cond_code / emit_binop 新增 ctx: &Ctx
参数（调用点 55 处补 ctx，本仓 ctx-first 惯例、调用方均在手）；
emit_dyn_binop 同步补 ctx（其 box 调用所需）。各帮手内部
用户面错误改 eerr_ctx（守卫：diag_anchor 同行才给列）：
box 3、unbox 3、cond 1、binop 12、slice_bound 1（ctx 本有）、
emit_comp_bound 1（ctx 本有）、emit_pow 1（ctx 本有）、
emit_dyn_logic 的 map_err 1，共 23 点。

## 保留 2 点（登记理由）

emit_binop 的 Pow 路由与 emit_dyn_binop 的 and/or 路由各一处
internal error：均为分发不变量断言（到达即编译器 bug），
非用户诊断，保持纯行形态，与 convert_scope 保留同例。

## 验证

- cargo build 通过；tests-diag ALL PASS（77 checks）。
- 运行时 JSON 实测：字符串比较 1:1、字符串算术 1:1、静态
  列表 in 2:1、** 需数值 1:1、除法需数值 1:1——均由语句
  anchor 给列（此前 null）。

块 3 总账：已清 487 + 23 = 510 / 524，保留 14（3e 7 + 永久
保留 4 + 3c 保留 1 + internal 保留 2）。
