# DIAG-BLOCK3-SLICE3D3-RESULT — 3d 第三族：ensure_fn / isinstance / async 8 点带列

日期：2026-12-02。分支 diag-block3-slice3d3，基线 main 7129b4c（3d-ii 已落地）。

## 改动（crates/psa-cli/src/emit.rs）

- ensure_fn 参数 line 改 anchor：4 处调用点错误（类型不兼容 /
  未定义函数 / 参数个数 = PSA-E3010 / 字符串值封锁）指调用方
  anchor；第 5 处递归预置返回类型错误指 def.anchor（肇事者是
  被定义函数本体）。调用方穿线：fn_val / closure_val /
  method_callable 传已有 anchor；emit_async_def 传 def.anchor；
  emit_expr_inner 的直接调用点以 expr_span_start(callee) 取被
  调用名本体位置，无 span 时退 at(line,0,None) 纯行。
- emit_async_def 的默认值拒绝改指 def.anchor。
- emit_isinstance_check 参数 line 改 anchor：Name 目标绑定
  span、未知名错误指 span.start；tuple 递归与顶层调用以
  expr_span_start(目标) 穿线；非 Name/元组目标的兜底错误指
  传入 anchor（字面量等无 span 目标保持纯行，AST 既定口径）。

## 验证

- cargo build 通过；tests-diag ALL PASS（77 checks）。
- 运行时 JSON 实测：E3010 参数个数 3:5（x = f(1) 的 f 本体，
  此前 null——本片框定点名点位已清）、单态类型不兼容 4:5、
  isinstance 未知类名 1:19、isinstance 兜底纯行（如设计）、
  async 默认值拒绝 1:1。

块 3 总账：已清 470 + 8 = 478 / 524，保留 46（3d 余 34 +
3e 7 + 永久保留 4 + 3c 保留 1 + 3d-ii 保留 1 - 普查差额 1）。
