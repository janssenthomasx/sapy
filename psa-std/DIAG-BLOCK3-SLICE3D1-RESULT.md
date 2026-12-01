# DIAG-BLOCK3-SLICE3D1-RESULT — 3d 第一族：注册表 + callable 解析 15 点带列

日期：2026-12-02。分支 diag-block3-slice3d1，基线 main 5268999（3c 已落地）。

## 先行更正（普查口径）

3d 开工先按现树重普查：emit.rs 裸 eerr( 实存 62 点（census 的
61 近似，函数名多为转述、rewrite_expr 实存 1 点而非 14——其余
早经前片 eerr_ctx 覆盖）。另 PSA-E3010 有两副面孔：「missing
required argument」点已是 eerr_ctx；「takes N, called with M」
点在 ensure_fn 内，归 3d 第三族。本批按族推进：注册表/callable
（本批 15）→ 转换族 5 → ensure_fn/调用族 8 → 值码帮手 18 →
binop 族 16。

## 改动（crates/psa-cli/src/emit.rs）

- build_class_registry 5 点：eerr(c.line) -> eerr_at(Some(c.anchor))，
  ClassDef 本带 anchor，无签名变化（duplicate / 与函数同名 /
  与 builtin 同名 / 基类未定义 / 属性须字面量）。
- fn_val_code / closure_val_code / method_callable_id：参数
  line: u32 改为 anchor: SourceAnchor，内部 10 点改 eerr_at，
  ensure_fn 仍以 anchor.line 调用。调用方穿线：
  fn_val 的 Name 臂传 span.start（真列）；FnVal / ClosureVal
  为无 span 节点，传 SourceAnchor::at(line, 0, None) 保持纯行
  （守卫不给列，不编造）；method 绑定 pins 改携 def.anchor，
  构造路径传 __init__ 的 def.anchor。

## 验证

- cargo build 通过；tests-diag ALL PASS（77 checks）。
- 运行时 JSON 实测 7 例全对：duplicate class 3:1、builtin
  同名 1:1、基类未定义 1:1、属性字面量 1:1、函数同名碰撞 3:1、
  fn 值默认值拒绝 3:5（g = f 的 f 本体）、method pin 默认值
  拒绝 2:5（方法 def 本体）。

块 3 总账：已清 451 + 15 = 466 / 524，保留 58（3d 余 47 +
3e 7 + 永久保留 4 + 3c 保留 1 - 本批与普查差额调整 1）。
