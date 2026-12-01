# DIAG-BLOCK2-RESULT — psa 结构化诊断 · 第 2 块（对比测试层 + 负例全审计）

日期：2026-12-01。树：/media/vdb/sapy-tails，分支 `diag-block2`（基线 8f7af04 = sapy main）。
范围：设计 ERROR-FORMAT-DESIGN §7 验收计划的对比测试层——全部既有负例在新格式下
有对比测试（文本 + JSON 双份），并对全部负例做注册表覆盖审计与再裁定。
未改任何 src/ 代码（见 §1 定性）；未碰 SAB；未改宿主。

## 1. 开工定性：接线已在前批落地，本块补的是验收层

盘点基线 8f7af04 的实测状态（本块开工时逐项验证）：

- 编译期诊断已全线结构化：diag.rs 的 Diagnostic 对象 + diag_registry.rs
  406 条模板注册表，lexer/parser/emit 三个包装函数均已改为构造 Diagnostic；
  人读文本与 NDJSON 均为同一对象的渲染（设计 §1 原则 2 已兑现）。
- `psa --error-format=json` 在 emit 与 check 两条路径上均输出结构化诊断
  （check 路径实测与 emit 同一份 JSON，见 §3）。
- 多点位已带 role：use-after-move 的 sites = [use（行+列）, move（行+列）]，
  use-after-del 同形（use/del）；lex/parse 的 token 点位带列。
- 审计（audit_registry.py，本块实跑）：39 个负例（语料 12 + examples 12 +
  reject_list + tests-diag 10 + 运行时负例 4）中，全部编译期拒绝都落在真实
  注册码上，**0 个落 fallback 码**（PSA-L900/P900/E9000）。

故本块的工作 = 设计 §7 的对比测试层 + 负例再裁定，不动发射与诊断产生逻辑。

## 2. 对比测试层（crates/psa-cli/tests-diag/）

- cases.txt：9 → **13 个钉死码**。新增 PSA-P054（chain_call）、PSA-E2032
  （dyn_rebind）、PSA-E5069（powexp）、PSA-E3010（missing_arg_positional），
  四个新负例逐字取自 bench 语料的 reject 文件，各配合法孪生。
- 断言升级（全部编译期负例，文本 + JSON 双份）：
  - JSON：code / kind 与钉死值一致；sites 与 cases.txt 的 site-spec 列
    **逐项全等**（个数、顺序、行、role——多点位的 use/move、use/del 均钉死）；
    **hint 必须非空**；schema 必填字段齐全。
  - 文本：首行 `error[<code>]:`，且必须含 `hint:` 行。
- corpus_cases.txt（新）：语料 8 个 reject 对语料文件本体钉死（同上断言）；
  4 个历史 reject_* 名（见 §4 再裁定）钉为干净发射。语料目录缺席时该节
  跳过并注明（PSA_CORPUS 可指定，默认 /media/vdb/psa-bench/corpus）。
- runtime_cases.txt（新）：运行时负例两层钉法——
  - 默认层（设计 §7.2 退化口径）：emit 成功 + 发射产物（程序/运行时模块）
    在受检路径上含 panic(<码>) + `psa explain <码>` 的 rule/摘要与总表一致。
    覆盖 exc2_uncaught（77100）、t_argparse_bad（77161，发射层钉）、
    rt_static_overflow（77080，新增静态溢出用例）。
  - e2e 层（PSA_E2E=1，本块在 25027 bench 宿主环境实跑，e2e_build.sh 封装
    配方）：outcome 列真断言——panic 行须以 rc≠0 且 stderr 含
    `PANIC: code=<码>` 结束；ok 行须干净运行并打印钉死文本。
    实测：exc2 → rc=172 PANIC 77100；rt_argparse_noargs（新增，parse_args
    缺必填参数）→ usage 先行 + PANIC 77161；rt_static_overflow → rc=152
    PANIC 77080；overflow1 → rc=0 打印 9223372036854775808（动态提升）。
- explain_cases.txt：新增 77161、77080 两行。
- 套件结果：默认 **ALL PASS（72 checks）**；带 PSA_E2E=1 **ALL PASS（78 checks）**。

## 3. check 路径同源验证

语料 reject_use_after_move 以 `--error-format=json check` 实跑：输出与 emit
路径逐字同一份 JSON 诊断（PSA-E1001，sites [5:11 use, 4:6 move]，note/hint
齐全）——机读层覆盖 emit/check 两路（设计 §4.1）。

## 4. 负例再裁定（KNOWN-GAPS.md 已同步落账）

审计中 5 个「名为 reject、emit 却放行」的文件逐个查发射产物，全部为
**形状已被实现、名字过期**，无一是「下游无码拒绝」：

- reject_d3_lambda_capture：D8 闭包转换后合法（2026-11-30 已裁，E5002 退役）。
- reject_dyn_multiprint：print(动态值, 1) 发射完整多参打印（值+分隔+第二参+换行）。
- reject_fstr_spec：f"{3:.2f}" 发射 __psa_format_value(…, ".2f")，格式规格已实现。
- reject_fstr_value：f"n={1}" 发射 __psa_str_from_i64 插值，已实现。
- crates/psa-cli/reject_list.psa：v0.1 时代负例（禁列表/下标），早已支持。

另两条运行时再裁定：

- examples/overflow1.psa：普查列作 77080 负例，但 R1964 B_panic 裁定后动态
  溢出提升为 bigint——现为动态正例（e2e 实测打印 9223372036854775808）；
  77080 负例类由静态路径（rt_static_overflow）承接。
- psa-std/e2e/t_argparse_bad.psa：从不调用 parse_args，运行时 benign
  （打印 "unreachable"，与 CPython 一致）；其钉法为发射层（argparse 拼接码
  含 77161 路径），活的 77161 运行时负例为 rt_argparse_noargs。

## 5. 清晰度自查清单（设计 §7.4，逐条实测）

语料 8 reject + 套件 13 负例，共 21 条编译期诊断，逐项核：

| 项 | 结果 |
|---|---|
| 有编号 | 21/21（全部真实注册码，0 fallback） |
| 有位置 | 21/21（主 site 行号全有；lex/parse token 点位与 move/del/use 点位带列，其余 emit 点位 col 为 null——管线列信息覆盖面问题，属设计 v2 项） |
| 多点位带 role | use-after-move（use/move）、use-after-del（use/del）双点位全等钉死 |
| 有原因 | 21/21（message 自明；其中 E2053/E1001/E1002/E2032 另有 note 行） |
| 有改法 | 21/21（hint 非空，套件已机械断言） |

运行时 4 码（77080/77100/77161 + explain 77161/77080 新增行）：编号、总表
rule/摘要/修复提示齐全，现场 PANIC 行经 e2e 层实测与码一致。

## 6. 硬门（逐项实测，基线 = 8f7af04 二进制 vs 本分支二进制）

- cargo test -p psa-cli：**26 passed, 0 failed**（与基线同数，本块无 src 改动）。
- psa-std/check_panic_codes.py：**PASS**（发射集 == 表键集 − reserved，主表 == JSON）。
- 语料（/media/vdb/psa-bench/corpus，73 文件）：发射名集不变——**65 ok /
  同 8 个 reject**（chain_call、d3_missing_arg、d3_multi_value、
  d3_nonliteral_default、d3_unknown_kwarg、dyn_rebind、powexp、
  use_after_move）；65 个 ok 的程序 .sla 与 psa_runtime.sla **逐字节一致**
  （全 73 文件 rc+双哈希清单 diff 为 NONE）。
- splice 消费方端到端：json1、class1 以 sa 宿主 build-exe 后运行，stdout
  与基线 **逐字节一致**（sha256 json1 d3730adf…、class1 97705384…，双边同值）。
- 发射计时（语料 65 ok，中位数）：基线 3.51 ms → 本分支 3.59 ms，同级无回退。

## 7. 留给第 3 块的项

- 列号覆盖面：emit 阶段多数点位 col 仍为 null（设计 §8 的 v2 项，需动
  AST 列信息贯通），本块只钉现状（行+role 全等），不钉 col 的有无。
- diag_registry.rs 的生成器 gen_registry.py 不在本树内（文件头自述
  GENERATED），注册表条目的增改目前靠手改生成文件——生成器归位或
  改为手写注册表，留第 3 块定夺。
- psa-std 模块负例（17 个 *_neg_main.sla）的现场码断言升级（设计 §7.2
  对 run_*_harness.sh 的要求）属 psa-std harness 批，不在本块范围；
  本块只覆盖 psa 侧负例（语料 + examples + e2e 三个 .psa 运行时负例）。
- 宿主转述 H003 的映射深度（下游拒绝的用户源码定位）已有 hostdiag 基础，
  本块未展开；语料与 examples 中已无「下游无码拒绝」存量（§4 全数再裁定完毕）。

## 8. 提交

- 7ce219a 对比测试层主体（cases/corpus/runtime 三表 + 断言升级 + 新用例 +
  KNOWN-GAPS 再裁定 + README）。
- 本报告与其前一笔（e2e 层：e2e_build.sh + outcome 列 + rt_argparse_noargs +
  t_argparse_bad 再裁定注记）同批落盘。
