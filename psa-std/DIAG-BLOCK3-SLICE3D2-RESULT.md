# DIAG-BLOCK3-SLICE3D2-RESULT — 3d 第二族：转换族 4 点带列 + 1 点保留

日期：2026-12-02。分支 diag-block3-slice3d2，基线 main e94105d（3d-i 已落地）。
范围：convert_scope / Rw 转换族裸 eerr 5 点。

## 改动（crates/psa-cli/src/emit.rs）

- ChildResult 新增 anchor 字段：扫描侧以子 Func 的 anchor
  （site_anchor，本已在手、邻位内部错误已用此式）记录。
- take_site 改收 anchor 参数：两处 internal error 改 eerr_at；
  Def 调用方传 f.anchor；Lambda 节点按 AST 既定约定只有行
  （ast.rs 明文不得编造列），传 at(line, 0, None) 保持纯行。
- site_value 的 capture 解析错误改指 cr.anchor（子 def 本体）。
- Rw 新增 hoist_anchor：While 臂与 Match case 循环在置
  hoist_forbidden 时同步置入所属语句 / case 的 anchor 并恢复；
  rewrite_expr 的「captured 变量在 while 条件 / match guard /
  pattern 上调方法」拒绝由 line 0 改指该 anchor——这是用户
  面向的响亮拒绝，此前完全无位。

## 保留 1 点（登记理由）

convert_scope 末尾 site count mismatch：编译器内部不变量
（scanner/rewriter 遍历发散），无对应用户构造，line 0 是其
设计位置（触发即编译器 bug 报告），不附语句列以免伪装成
用户点位。

## 验证

- cargo build 通过；tests-diag ALL PASS（77 checks）。
- 运行时实测：captured 变量 while 条件方法调用拒绝，此前
  line 0 无位，现指 while 语句 5:5。其余 3 点为 internal
  error 路径（构造不可达），以代码路径 + 邻位先例验证。

块 3 总账：已清 466 + 4 = 470 / 524，保留 54（3d 余 43 +
3e 7 + 永久保留 4 + 3c 保留 1 + 本批保留 1 - 普查差额 2）。
