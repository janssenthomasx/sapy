# DIAG-BLOCK3-SLICE3C-RESULT — parser perr 65 点：64 带列 + 1 保留

日期：2026-12-02。分支 diag-block3-slice3c，基线 main dbe7ca9（3b 已落地）。
范围：DIAG-BLOCK3-SLICE3-FRAME.md 批 3c（census §3 parser 组 65 点）。

## 改动（crates/psa-cli/src/parser.rs）

新增 perr_at(line, anchor, msg)：anchor 在诊断行上且非 synthetic、
col >= 1 才经 Diagnostic::parse_col 带列，否则回落 perr 原样——
与 emit 的 eerr_ctx 同一守卫纪律，列绝不跨行投影、绝不编造。
65 点逐点按肇事 token 分类穿线：

- prev_tok（bump 后 found {:?} 类）30 点：class/func/param 名、
  loop 变量、import 名与别名、case 行、pattern 数字、except 元组
  与 as 名、with/global/del/赋值目标/lambda 参数、表达式兜底等。
- cur_tok（peek 判定类）24 点：多重继承逗号、class/match 体须
  块、pattern 的点/括号/赋值窥视、星号导入、range 步长逗号、
  raise from、lambda 默认值、参数序判定，及 self.line() 组
  （块内 import、链式比较、调用点解包/重复 kwargs/位置在后、
  空块、comprehension 须 for 起头）。
- 构造头 anchor 8 点：for 的 continue/多目标、match 须有 case、
  try 三判定、assert 消息须字符串字面量（语句 anchor）。
- 特殊 2 点：del 属性合并禁令指 toks[pos+3] 的逗号本体；
  walrus 目标错误在 parse_expr 前捕 first_anchor 指目标表达式
  首 token。

## 保留 1 点（登记理由）

f-string 字段尾随 token（parse_fstr_expr）：其子解析器的 token
由字段文本单独词法生成、列为字段相对列而非源码列，附上即假
点位；字段源码列未穿入该函数。代码处已注记。

## 验证

- cargo build 通过；tests-diag ALL PASS（77 checks，既有 pin
  的行列均未被扰动）。
- 运行时 JSON 实测 13 例全对（含基线下 col 均为 null）：
  class 名 1:7、param 名 1:7、星号导入 1:15、块内 import 2:5、
  try 无 except 1:1、except 元组类名（经 expect 路 3:8 先行
  拒绝）、walrus 目标 1:6、del 逗号 1:8、comprehension 目标
  1:12、range 步长逗号 1:20、lambda 参数 1:12、match case 行
  4:5、pattern/其余类同批抽核一致。

块 3 总账：已清 387 + 64 = 451 / 524，保留 73（3d 61 + 3e 7 +
永久保留 4 + 本批保留 1）。
