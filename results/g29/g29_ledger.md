# G-29 逐项账本：G-24 至 G-28 对目标验收口径
# 基线 sapy main 15167803（G-28 落地提交）。口径：(A) 全部负例有文本加 JSON
# 双份对比测试；(B) 正例零回退；(C) 每条诊断过编号/位置/原因/改法四项自查。
# 图例：[覆] 已覆盖／[部] 部分覆盖／[N/A] 不适用（有裁定或设计依据）／[缺] 未覆盖。
# 证据详见 g29_diag_census.result；探针见 probes/。

## G-24（map 失败补结构化 JSON site，d332002）
| # | 验收项 | 结论 | 证据 |
|---|--------|------|------|
| G24-A1 | 26 形状 text+JSON 双口径探针 | [覆] | check_map_sites；探针各 156 件 |
| G24-A2 | 8 个新得 sites 内容断言 | [覆] | p03/p04/p06/p11/p12/p17/p18/p19，site 值逐项钉死 |
| G24-A3 | 18 个诚实空 sites 空断言 | [覆] | spec 为空时断言 sites == [] |
| G24-B1 | 正例零回退 | [覆] | p00/p00s rc=0；四 harness 全清；现头套件 295 全绿 |
| G24-C1 | H012 六规则编号/原因/改法 | [覆] | HOST_RULES 六条皆有摘要加 hint |
| G24-C2 | H012/H013 位置 | [覆] | 8 形状有真实 site；18 形状诚实空（muse 34726 裁定） |
| G24-C3 | H013 编号/原因/改法 | [覆] | HOST_RULES 一条，摘要加 hint；p14 探针 |
| G24-C4 | byte_offset 加法式 schema | [覆] | Site 加 byte_offset；p03/p04/p06 带 40/0/46 |
| G24-R1 | p23 mapping.note 不镜像 | [N/A] | muse 34726 裁定 (4)，观察结案；hostdiag 3 单测现头仍绿 |

## G-25（stdout 写收敛，c50ab2a6）
| # | 验收项 | 结论 | 证据 |
|---|--------|------|------|
| G25-A1 | 断管 text+JSON 双口径 | [覆] | check_broken_pipe；46 形状探针各 139 件 |
| G25-A2 | /dev/full 非 EPIPE 负例 | [覆] | check_write_full；d02/d03/d04 翻面 |
| G25-A3 | 两路皆断 | [覆] | 套件 emit >/dev/full 2>&- rc=1；探针 d08 |
| G25-B1 | 正例零回退 | [覆] | 28 形状不变；四 harness 全清；现头套件全绿 |
| G25-C1 | H014 broken-pipe 编号/原因/改法 | [覆] | 摘要已泛化，hint 在册；设计文档 §3.4 已同步 |
| G25-C2 | H014 位置 | [N/A] | stdout 失败无源位置；host 诊断 sites 空是设计 |
| G25-C3 | 透传 EPIPE 不走静默 141 | [覆] | 裁定 (1)；c02 0→1、d05/d07/d08 钉死 |
| G25-R1 | d06 不判别新旧 | [N/A] | fd 2 重开到 /dev/null，双侧 rc=1，只钉死结果 |

## G-26（P064 + current-dir H014，96b02e7a）
| # | 验收项 | 结论 | 证据 |
|---|--------|------|------|
| G26-A1 | 深嵌套负例 text+JSON | [覆] | neg deep_nest cases.txt；check_depth_shape 七形状双口径 |
| G26-A2 | 深 JSON/map 负例 text+JSON | [覆] | JSON-30000 H012 bad-map；边界 256/257 |
| G26-A3 | current-dir-unknown 负例 | [部] | explain 检查在册；套件内无运行时触发探针（仅故障注入证据） |
| G26-A4 | 边界 256/257 双口径 | [覆] | paren/call/JSON 三类边界皆 pin |
| G26-B1 | 正例零回退 | [覆] | ok_deep_nest；67 探针不变；G-28 轮 111 stem 复跑 0 差异 |
| G26-C1 | P064 编号/位置/原因/改法 | [覆] | 注册表在册；site 1:261；单测 depth_limit_classifies_p064 |
| G26-C2 | H014 current-dir-unknown 编号/原因/改法 | [覆] | HOST_RULES 第二条 H014 规则，摘要加 hint |
| G26-C3 | H014 current-dir-unknown 位置 | [N/A] | 环境失败无源位置；host 诊断 sites 空是设计 |
| G26-R1 | emit 41 处不变量未逐点反证 | [N/A] | G-26 survey §8(5) deferred，无新证据 |
| G26-R2 | OBS-1/OBS-3 不动 | [N/A] | muse 35038 裁定 (3) |
| G26-R3 | OBS-2 四处 checked | [覆] | srcmap.rs:663/672/684/693，溢出报 H012 |

## G-27（语句与模式嵌套扩 P064，84885c0a）
| # | 验收项 | 结论 | 证据 |
|---|--------|------|------|
| G27-A1 | 深语句/深模式负例 text+JSON | [覆] | neg deep_stmt/deep_pattern cases.txt；2 个 parser 单测 |
| G27-A2 | 相位探针 | [覆] | st-if-900-bad（旧 P062）、mp-3500-star（旧 abort）；13 个只换诊断 muse 已接受 |
| G27-B1 | 正例零回退 | [覆] | 87 形状不变；G-26 111 stem 复跑 0 差异；四 harness 全清 |
| G27-C1 | P064 编号/位置/原因/改法 | [覆] | 同一 P064/限值 256；site 257:1032 与 3:266；措辞由 G-28 泛化 |
| G27-R1 | with-open 阈值未二分 | [覆] | 本段已补：旧二进制首个 abort 在 864 层 (863, 864]；新二进制 256 通过、257 P064 |
| G27-R2 | class-in-class 不可达 abort | [N/A] | P006 深度 2 即拒，2000 层仍 P006 |

## G-28（P064 措辞泛化，15167803）
| # | 验收项 | 结论 | 证据 |
|---|--------|------|------|
| G28-A1 | 文案断言 text+JSON | [覆] | run_tests.sh:1261 explain PSA-P064 双口径 |
| G28-A2 | 消费者排查 gate | [覆] | sala/共享树/psa-uo-work//tmp 皆 0 命中；宽扫 152 文件 0 持有完整字面量 |
| G28-B1 | 正例零回退 | [覆] | G-27 221 stem RC-DIFF=0；G-26 111 stem RC-DIFF=0；四 harness 全清 |
| G28-C1 | P064 编号/位置/原因/改法 | [覆] | message/hint 已泛化；note 不变；码/规则/限值/rc/JSON 不变；注册表与设计文档同步 |
| G28-R1 | 规则名未改名 | [N/A] | muse 35557 已裁定：改名即 breaking |

## 跨项
- (A) 38 个负例文件 38/38 有 text+JSON 双口径：cases.txt 16 ＋ desugar 14 ＋ import 7 ＋ legal re-judged 1（lambda_capture）。audit 38 negatives，0 fallback。
- (B) 正例：现头 cargo 31、tests-diag 295、audit 38 全绿；四 harness 全清（struct 153、datetime 390、httpclient 9、b64 18）。
- (C) 注册表 425 条全有 hint；HOST_RULES 26 条全有摘要加 hint；P064/H012/H013/H014 四项自查见上。
- 本段新发现（§4.2）：assert 带消息 check 失败——探针实证已坏，未动码，等 muse 裁定修法路线。
- 本段新关闭：with-open 阈值（864）、PANIC-CODES 覆盖差（无差）、assert emit 侧旧账（已不成立）。
