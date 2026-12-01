# DIAG-BLOCK3-SLICE3D4-RESULT — 3d 第四族：try/return 校验帮手 9 点带列

日期：2026-12-02。分支 diag-block3-slice3d4，基线 main e0591be（3d-iii 已落地）。

## 改动（crates/psa-cli/src/emit.rs）

- handler_cond 2 点：eerr(h.line) -> eerr_at(Some(h.anchor))，
  ExcHandler 本带 except 关键词 anchor，无签名变化。
- validate_try：参数 line 改 anchor（调用方 Try 臂原丢弃的
  anchor 现绑定传入）；handler 内 raise 三点指 h.anchor，
  finally 内 raise 指 Try 语句 anchor。
- gen_check_returns：生成器带值 return 的拒绝改指该 Return
  语句自身的 anchor（递归扫描在匹配点绑定）。
- unify_ret 参数 line 改 anchor：Return 臂与
  emit_return_intercepted（参数同步改 anchor，内部其余 line
  用法改 anchor.line）穿线，类型不匹配指肇事 return 本体。
- emit_container_temp 的 internal error 改 eerr_ctx（ctx 在手）。

## 验证

- cargo build 通过；tests-diag ALL PASS（77 checks）。
- 运行时 JSON 实测 4 例全对：except 未知类 3:1、handler 内
  raise 3:1、finally 内 raise 1:1、生成器带值 return 3:5
  （均为对应语句本体列，此前 null）。

块 3 总账：已清 478 + 9 = 487 / 524，保留 37（3d 余 25 +
3e 7 + 永久保留 4 + 3c 保留 1 + 3d-ii 保留 1 - 普查差额 1）。
