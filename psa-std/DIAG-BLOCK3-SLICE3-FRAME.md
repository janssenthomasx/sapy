# DIAG-BLOCK3-SLICE3-FRAME — psa 诊断列号块 3 第三片框定

日期：2026-12-02。树：/media/vdb/sapy-tails，基线 main 0ceb49e（切片 2 已落地）。
来源：DIAG-BLOCK3-CENSUS.md §3 保留面 147 点。本片按构造 funnel 分批，
每批独立分支、独立落地、独立 RESULT；判读口径不变（tests-diag 钉死名集
+ JSON sites 实测，绝不编造列：列来源不成立的点逐点登记理由保留）。

| 批 | 范围 | 点数 | 形态 |
|---|---|---:|---|
| 3a | lexer.rs err 7 点（367 bad float；866；1148/1159/1170/1182/1232 f-string 组） | 7 | 逐点核列（tok_col / start / 当前扫描位），改走带列构造 |
| 3b | emit_program_with_map 程序级 3 点（重复 def/class） | 3 | 节点 Stmt::anchor 现成，eerr_at 同守卫 |
| 3c | parser.rs perr 65 点 | 65 | 逐点判定肇事 token（current/peek/保存 token）后穿线 |
| 3d | emit 无 ctx 帮手 60 点（帮手 46 + 模板/包围误判 14；含 PSA-E3010 的 missing_arg_positional 构造点）+ desugar 保留 3 点中的 rewrite_expr 1 点（同形态） | 61 | 改签名 span-threading，把调用方 span 穿进帮手 |
| 3e | main.rs import 点位 7 点 | 7 | 加载器接口改穿 import 语句 anchor |
| — | srcmap 2 点 | 2 | 永久保留 line-only（生成侧行号，psa 列本质不可得，理由已登记） |

合计 7+3+65+61+7+2 = 145；另 desugar 保留 2 点（site count mismatch /
PublishModEnv synthetic）为结构性无位、永久保留，连同 srcmap 共 4 点
构成 147 的最终保留底。预期本片清 143 点、保留 4 点收官块 3。
