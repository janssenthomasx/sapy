# G-31 逐项账本：psa 诊断面全量普查

# 基线 sapy main c8128929（G-30 落地提交）。口径：一切错误反馈有稳定编号、
# 出错位置、一句人话说明、可执行修复提示，且有 --error-format=json 机读形。
# 图例：[覆] 已覆盖／[部] 部分覆盖／[缺] 缺口（见 §5）／[N/A] 不适用（有裁定或设计依据）。
# 方法：静态枚举（注册表/HOST_RULES/PANIC 码表/全部 host 调用点/模板-调用点一致性）
# 加动态探针（text 与 JSON 双形，r1–r7）。只普查，不动代码。
# 证据详见 g31_diag_full_census.result；探针见 probes/（622 文件，171  stems 含 _j 变体）。

## §0 总账：枚举的出口总数与分类计数

| 出口面 | 计数 | 说明 |
|---|---|---|
| 注册表 diag_registry.rs 条目 | 425 | Emit 313、Lex 22、Parse 90 |
| 注册表 distinct 码 | 399 | E 313、L 22、P 64；90 条 Parse 条目共享 64 个 P 码（26 条多模板，设计如此） |
| HOST_RULES (diag.rs:357) 元组 | 26 | H002×7、H003×3、H004–H010×7、H012×6、H013×1、H014×2 |
| Host 码（H001/H011 另计） | 14 | H001 usage-error、H002、H003、H004、H005、H006、H007、H008、H009、H010、H011、H012、H013、H014 |
| 诊断码总数（注册表 + H 码） | 413 | 399 + 14；H 码不在注册表内 |
| PANIC 码表 panic_codes.rs | 122 | 114 活动 + 8 reserved（77137、77138、77139、77145、77147、77159、77179、77319）；范围 77010–77323，无重复码 |
| main.rs 退出路径 | 8 类 | usage_fail、read_psa_source、sla 子进程失败（H003 三规则）、build-exe 写/复制失败、emit 写失败、map-loc（H012/H013）、explain、version/help（非错误） |
| Fallback 码 | 4 | L900、P900、E9000（diag.rs:321–323）与内部 E6009（diag.rs:302，硬编码，不在注册表内） |
| 动态探针形状 | 约 120 | r1 22、r2 14、r3 10、r4 约 50、r5 约 15、r6 约 6、r7 约 3；探针文件 622 件 |

## §1 注册表 425 条：四要素静态核对

| # | 核对项 | 结论 | 证据 |
|---|---|---|---|
| S1 | 全部条目有 hint | [覆] | `hint: None` 计数 0；425/425 有 hint（g31_static.py） |
| S2 | 全部条目有编号 + 人话 message | [覆] | 425 条皆有 code + pattern；无空 pattern |
| S3 | 位置：classify 总挂 site | [覆] | diag.rs classify（258 行）总挂 site，行号至少有；render_text 658 行、render_json 789 行 |
| S4 | JSON 形：render_json 总出 code/rule/kind/sites/message | [覆] | 结构保证；探针双形逐项跑过（r1–r7） |
| S5 | note 缺 396 条 | [N/A] | note: Some 仅 29 条；note 是选填项，不计缺口 |
| S6 | internal 11 条 | [N/A] | internal: true 11 条（E60xx 段）；内部错误路径，见 G31-05 |
| S7 | clean 模板 252 条 | [覆] | clean: Some 252 条；仅 E6012 一处占位符计数不符，见 §6 已排除 |
| S8 | 模板↔调用点一致性 | [部] | 初筛 17 DEAD + 29 NOFB；逐项复核后误报见 §6，属实死条目见 G31-01 |

## §2 Host 诊断面（H 码）：四要素 + JSON 形

| # | 核对项 | 结论 | 证据 |
|---|---|---|---|
| H-A | HOST_RULES 26 条全部有摘要加 hint | [覆] | 逐条核对（diag.rs:357–382），见 §0 计数 |
| H-B | 全部 30 处 host 调用点都有 hint 来源 | [覆] | Diagnostic::host 按 (code, rule) 查表自动挂 hint；H001/H011 在调用点手工 .with_hint；逐个核对（g31_hosts.py） |
| H-C | H001 全部用法失败 text+JSON 齐、rc=2 | [覆] | 无参数、未知命令、缺文件、未知 flag、坏 --error-format、explain 缺码、map-loc 缺 map（r4 u_*，双形） |
| H-D | H002 全部形状齐 | [覆] | 缺文件、非 .psa、非法 UTF-8（含 site+note）、--map-out 写失败、build-exe -o 复制失败、缺模块、runtime 外来文件（r4/r5 h2_*，双形） |
| H-E | H003 三规则齐 | [覆] | cannot-run-host、host-pipeline-failed（假 sla 退出 1 加垃圾输出，host+mapping 对象齐全、raw 原文保留）、host-output-missing（build-exe + 假 sla 退出 0）（r5 h3_*，双形） |
| H-F | H004–H011 全部可达 | [覆] | H007 用两次 from-import 触发，H009 用模块字面量属性两次 from-import 触发（r4 h4–h11，双形） |
| H-G | H012/H013 map-loc 全部形状齐 | [覆] | 缺 map、坏 map、stale map、not-in-map、超 16MiB、坏 --col/--sla、互斥（r4 ml_*，双形） |
| H-H | H014 三形状齐 | [覆] | 断管 rc=141 静默、/dev/full 写失败 H014 rc=1 双形、current-dir 故障注入（getcwd_fail.c，LD_PRELOAD）rc=1 双形（r5 h14_*） |
| H-I | host 诊断 sites 为空 | [N/A] | muse 34726 裁定：只承载真实位置；H014 等空 sites 是诚实空 |
| H-J | --no-cache 拒绝 | [缺] | 见 G31-03：文本形裸 `Error:` 行无编号；JSON 形 H001 齐 |
| H-K | build-exe note 行进 JSON 模式 stderr | [缺] | 见 G31-04：`psa: note:...` 裸文本行位于 JSON 对象之前 |

## §3 PANIC 码表 122 码逐码核对

| # | 核对项 | 结论 | 证据 |
|---|---|---|---|
| P-A | 122 码无重复，范围 77010–77323 | [覆] | g31_panic.py；114 活动 + 8 reserved |
| P-B | 活动码全部有 category + summary + fix | [覆] | 114/114 齐；check_panic_codes.py PASS |
| P-C | reserved 码 fix 为 None | [N/A] | 8 码（77137、77138、77139、77145、77147、77159、77179、77319）无修复可言，设计如此 |
| P-D | explain 逐码扫过（122 码 + SPECIAL_CODES 14 条） | [部] | 0 结构问题；活动码 JSON 皆有 hint；文本形用 `fix:` 标签而非 `hint:` 标签（标签差异不是缺口）；6 码 explain 不带 hint，见 G31-02 |
| P-E | 注册表与 panic_codes.rs 两边对版 | [覆] | PANIC 码表与运行时发射码覆盖差为空（G-29 已核，122 码 = 114 活动 + 8 reserved，双向差集皆空） |

## §4 动态探针矩阵（text + JSON 双形）

| 轮次 | 内容 | 形状数 | 结论 |
|---|---|---|---|
| r1 | 词法/发射 fallback 初筛 + 澄清形状 | 22 | 11 形状落 L900、7 形状落 E9000、1 形状落 P900；澄清见 §6 |
| r2 | bytes/f-string/walrus/genexp 追补 | 14 | 补 4 个 L900 形状（bytes 转义簇）、1 个 E9000 形状（genexp walrus，emit_genexp2） |
| r3 | 变体复核（截断/未闭合转义双变体） | 10 | trunc2/unterm2 与 r2 同形状，属重复变体；emit_genexp_walrus_elem 走已注册 E5089 |
| r4 | host/usage/explain/map-loc 矩阵 | 约 50 | H001–H014、explain 全部 SPECIAL_CODES + 122 panic 码、map-loc 查询 mapped/unmapped rc=0 |
| r5 | H003/H014 故障注入 + build-exe | 约 15 | 假 sla 三形状、断管、/dev/full、getcwd 故障注入全过 |
| r6 | explain 扫码 + 补充形状 | 约 6 | 122 码逐码 explain；lex_fdebug2 等补充 |
| r7 | map-loc 坏参 + 补充形状 | 约 3 | ml 坏参矩阵；h3_outmissing_bexe 等 |

## §5 缺口名单（只列出、不修、不立 DEF，等 muse 裁定）

### G31-01（高）：20 个可达形状落到 fallback 码，9 条注册表条目已死

- 落点：L900×11、E9000×8、P900×1。Fallback 文本形与 JSON 形本身四要素齐全
  （有编号 L900/P900/E9000、有位置、有 message、有通用 hint），缺的是**稳定专属编号**：
  同一 fallback 码承载多条不同消息，消费者无法按码区分；且 9 条注册表条目已死，
  说明注册表与发射点已漂移。
- L900×11（probes/r1–r2，text 与 JSON 双形各一份）：
  1. `x = 0b102`（坏 radix）→ `error[PSA-L900]: bad radix literal`（r1/lex_radix；注册表 L004 已死）
  2. `x = b"a\q"`（bytes 非法转义）→ `unsupported escape \q in bytes literal`（r1/lex_esc_bytes；L006 已死）
  3. `x = b"abc`（未闭合 bytes）→ L900（r1/lex_unterm_bytes；L011 已死）
  4. `x = b"""abc`（triple-quoted bytes）→ L900（r2/lex_bytes_triple；L019/L020 已死——功能已落地，错误本身消失）
  5. bytes 非 ASCII → L900（r2/lex_bytes_nonascii）
  6. `x = b"a\x1"`（截断 `\x` 转义，闭合与未闭合双变体）→ L900（r2/lex_bytes_esc_trunc、r3/lex_bytes_esc_trunc2）
  7. `x = b"a\xy"`（坏 `\xNN`）→ L900（r2/lex_bytes_esc_bad）
  8. `x = b"a\400"`（八进制超 `\377`）→ L900（r2/lex_bytes_octal）
  9. `x = b"abc\`（行尾未闭合转义，双变体）→ L900（r2/lex_bytes_esc_unterm、r3/lex_bytes_esc_unterm2）
  10. `x = f"{1!z}"`（f-string 非法 conversion）→ L900（r1/lex_fconv_bad）
  11. `x = f"{1!r q}"`（conversion 后非法字符）→ L900（r2/lex_fconv_colon）
- E9000×8（probes/r1–r2、r5，text 与 JSON 双形各一份）：
  1. `x = bytes(65, "utf-8")` → `bytes() with an encoding argument is not supported in v1`（r1/emit_bytes；E5051 已死）
  2. `while (x := 1) == 1:`（while 条件内 walrus 比较）→ E9000（r1/emit_walrus_while）
  3. `while ((x := 1) == 1):`（while 条件内 walrus，括号比较）→ E9000（r1/emit_walrus_nested）
  4. `while (x := (y := 1)):`（walrus 嵌套在 walrus 值内）→ E9000（r2/emit_walrus_nested_val）
  5. `x = ((y := 1) for y in [1])`（生成器表达式内 walrus）→ E9000（r5/emit_genexp2）
  6. `x = "a" is "b"`（静态 `is`）→ E9000（r1/emit_is_static）
  7. `nonlocal x`（模块级）→ `nonlocal declaration not allowed at module level`（r1/emit_nonlocal_mod）
  8. `def f(x=lambda: 1):`（参数默认值里的 lambda）→ E9000（r1/emit_lambda_default）
- P900×1：`x = (1 + 2 := 3)`（`:=` 目标非 plain name）→
  `error[PSA-P900]: the target of := must be a plain name`（r1/parse_walrus_target）
- 已死注册表条目 9 条（调用点已无发射，静态 + 探针双重确认）：
  L004、L006、L011、L019、L020（L019/L020 的功能已落地，错误本身消失）、
  E5038、E5041、E5014（float 功能已落地：print(3.5)/str(3.5)/f"{3.5}" 均 rc=0）、E5051。
  另 E5002/E1028/E5087 是退役留档（note 写明 retired），不计入死条目，见 §6。
- 计数更正：前期小结曾记 E9000×7、合计 19 形状；复核探针原文后更正为 E9000×8、
  合计 20 形状（emit_genexp2 是独立形状，r2 的 emit_genexp_walrus 走已注册 E5049，
  r5 的 emit_genexp3 走已注册 E5049，r3 的 emit_genexp_walrus_elem 走已注册 E5089，
  三者均不计入 fallback）。
- Fallback 原文例（r1/lex_radix.text.err，全文）：
  `error[PSA-L900]: bad radix literal` / `--> lex_radix.psa:1:5` /
  `hint: this error is not in the diagnostic registry yet; please report it with the source file`
  JSON 形（r1/lex_radix.json.err，全文）：
  `{"code":"PSA-L900","rule":"unclassified-lex-error","kind":"lex","file":"lex_radix.psa","sites":[{"line":1,"col":5,"role":"offending-token","snippet":"x = 0b102"}],"message":"bad radix literal","hint":"this error is not in the diagnostic registry yet; please report it with the source file"}`

### G31-02（中）：`psa explain` 对 6 码不带 hint

- `psa explain` 对 E1001、E1002、E6009、E9000、L900、P900 六码不带 hint
  （text 无 `hint:` 行、JSON 无 `hint` 字段），而运行时诊断本身带 hint
  （E1001/E1002 是具体 hint，fallback 码是 G-03 通用 hint）。
- 证据（probes/r4）：ex_PSA-E1001.text.err 全文：
  `PSA-E1001 (use-after-move)` / `  use of a name after it was moved; the diagnostic carries two sites (the use and the move)`；
  ex_PSA-E1001_j.err 全文：
  `{"code":"PSA-E1001","rule":"use-after-move","kind":"emit","sites":[],"message":"use of a name after it was moved; the diagnostic carries two sites (the use and the move)"}`（无 hint 字段）；
  ex_PSA-E9000.text.err 全文：`PSA-E9000 (unclassified-emit-error)` / `  an emit error whose message is not in the registry yet`（无 hint 行）。
  对照：ex_PSA-H001.text.err 带 `  hint: run `psa help` for usage`；E5002、E1028、P064 等 explain hint 齐全。
- 根因指向：explain 家族（main.rs:2320–2685）对 SPECIAL_CODES（main.rs:2293，14 条）中
  E1001/E1002/E6009/E9000/L900/P900 六码不挂 hint；其余码 hint 齐全。

### G31-03（低，设计决定待 muse 再确认）：`--no-cache` 拒绝的文本形是裸 `Error:` 行、无编号

- `psa --no-cache emit` 与 `psa --no-cache version` 的文本形均为裸 `Error:...` 行加 usage 全文，
  无诊断编号、无 `--> 位置`、无 hint；rc=1。JSON 形是带码的 H001 对象，齐全。
- 证据（probes/r4/u_nocache_emit.err，全文首行）：
  `Error: --no-cache only applies to commands that compile; psa emit only writes .sla and uses no cache`
  后接 usage 全文；u_nocache_emit_j.err 全文：
  `{"code":"PSA-H001","rule":"usage-error","kind":"host","sites":[],"message":"Error: --no-cache only applies to commands that compile; psa emit only writes .sla and uses no cache","hint":"run `psa help` for usage"}`。
- G-19 定了文本模板原样保留；是否维持现状请 muse 定。

### G31-04（低）：build-exe 的 `psa: note:...` 信息行在 `--error-format=json` 下仍以裸文本进 stderr

- build-exe 在 JSON 模式下，stderr 第一行是裸文本 `psa: note: no .sa_cache/build-exe entry for this build; using the host's direct output (ok)`，
  之后才是 JSON 诊断对象；严格按行解析 stderr 的 JSON 消费者会被绊住。
- 证据（probes/r5/h14_curdir_j.err，全文）：
  `psa: note: no .sa_cache/build-exe entry for this build; using the host's direct output (ok)` /
  `{"code":"PSA-H014","rule":"current-dir-unknown","kind":"host","file":"ok.psa","sites":[],"message":"cannot determine the current working directory: No such file or directory (os error 2)","hint":"change to a directory that exists and rebuild; the working directory was removed during the build"}`，rc=1。
- 另：`version`/`help` 在 JSON 模式下也输出纯文本（非错误，不在目标口径内，仅作观察；r4 v_help_j/v_version_j）。

### G31-05（低，静态）：内部错误用 `Diagnostic::emit(0, ...)`，site 行号为 0

- `eerr_at` 兜底（emit.rs）与 srcmap.rs:837/849 两个 `Diagnostic::emit(0, "internal error:...")`
  会产生 line 0 的 site（文本形 `--> line 0`、JSON 形 `"line":0`），不是真实位置。
- 可达性未证实：内部错误路径，正常输入未触发；本轮探针未复现。
- 另：§7.1 对照套件覆盖缺口——见 §7。属套件覆盖缺口，非单个诊断缺四要素。

## §6 已排除（不列入缺口）

| # | 项 | 结论 |
|---|---|---|
| X1 | P064 | 调用链直传（msg 经变量传，`bump_depth` parser.rs:193–205），探针证实码正确 |
| X2 | E2067–E2071 | 经 `cond_code`（emit.rs:6934）直传，探针证实码正确 |
| X3 | E5002/E1028/E5087 | 退役留档，note 写明 retired；E1028 文案仍被 `Ctx::declare`（emit.rs:642）引用但用户代码不可达（`x=1; x=2` 重绑定 rc=0） |
| X4 | E6012 clean 占位符计数不符 | clean 的设计本意是隐藏细节，`fill()` 静默丢被捕名字是无害观察 |
| X5 | reserved panic 码无 fix | 设计如此（无修复可言） |
| X6 | host 诊断 sites 为空 | muse 34726 裁定：只承载真实位置 |
| X7 | H014/透传 EPIPE、断管 rc=141 | G-24–G-30 已关账项 |
| X8 | 49 处 `eerr_ctx` 传变量 `&m` | 已查清全部来自 `Ctx::declare`（E1028 文案）与 `emit_dyn_store`（只透传 declare 错误），无隐藏未注册消息 |
| X9 | explain 文本形用 `fix:` 标签而非 `hint:` 标签 | 标签差异，不是缺口 |
| X10 | 字符串转义走 L009 正常；bool 条件走 E2069/E2070 正常；kwargs 计算函数值走 E5062 正常；`__psa_env` 参数两种形状均 rc=0；f-string debug 字段报错消息存在但本轮未找到触发形状（`f"{1=2}"` 与 `f"{x=1}"` 均走已注册 P063）；巨大整数 `99999999999999999999999` rc=0（被接受，非错误）；E5046 是活的（函数返回 float 再插值触发，`print(f"{f()}")`，clean 文案与 pattern 不同是设计） | 澄清，非缺口 |

## §7 ERROR-FORMAT-DESIGN §7.1 对照：套件覆盖计数

- §7.1 要求每个已注册编译期码各有一个负例 .psa（text+JSON 双形）加一个合法 twin
  （除退役码 E5002/E5087）。
- 实测：tests-diag/cases.txt 与 run_tests.sh 直接提及仅 13 个码；
  399 个 distinct 注册码中 386 个未被点名（g31_cover.py：E40×95、E50×89、E20×69、
  E10×25、E30×14、E60×12、P01×10、P02×10、P03×10、P04×10、L00×9、L01×9、
  P05×9、P00×8、P06×4、L02×3）。
- 交叉核对：38 个 neg 文件实际行使 36 个 distinct 码（28 注册码 + 8 H 码，audit 日志），
  与“点名 13 码”口径不同但结论一致：约 370 个注册码无套件内负例对比测试。
- 四要素本身是结构保证的（全部有 hint、总有 site、总有 JSON 形），缺的是逐码的运行时证据。
  属套件覆盖缺口，非单个诊断缺四要素；是否补套件请 muse 定。

## §8 验收读数（基线回归，本段只普查）

| 项 | 读数 | 日志 |
|---|---|---|
| cargo test -p psa-cli | 31 passed，0 failed | /tmp/g31_cargo.log（CARGO_RC=0） |
| tests-diag | ALL PASS（297 checks） | /tmp/g31_tests.log（TESTS_RC=0） |
| audit_registry.py | 38 negatives，0 on fallback codes | /tmp/g31_audit.log（AUDIT_RC=0） |
| struct harness | 153 行，diff vs BASELINE/FRESH 皆 clean | repro/g14/harness_g31.log |
| datetime harness | 390 行，diff vs BASELINE/FRESH 皆 clean | repro/g14/harness_g31.log |
| httpclient harness | 9 行，diff vs BASELINE/FRESH 皆 clean | repro/g14/harness_g31.log |
| b64 harness | 18/18 byte-identical | repro/g14/harness_g31.log |
| 新二进制与 G-30 二进制 | 同 sha256 606a94f6（同源码同工具链，构建可复现） | /media/vdb/psa-g31-target/release/psa |

## 附录：证据指针

- 工作树：/media/vdb/psa-g31-survey（分支 psa-g31-survey，钉 c8128929）
- 二进制：/media/vdb/psa-g31-target/release/psa（3673624 字节，sha256 606a94f6aadde2f084693c453b229a6ab6981ceb6e64068618412a5080cfc8dc）
- 标准 PSA_SLA：/media/vdb/plugin-87b451bc/zig-out/bin/sla（sha256 ce5d26f4）
- 探针：/media/vdb/repro/g31/probes/（r1–r7，622 文件）
- 探针脚本：/tmp/g31_probes{1..7}.sh；静态脚本：/tmp/g31_static.py、/tmp/g31_agree.py、/tmp/g31_cover.py、/tmp/g31_hosts.py、/tmp/g31_panic.py、/tmp/g31_sweep.py、/tmp/g31_static_lib.py、/tmp/g31_unres.py、/tmp/g31_unres2.py
- 构建日志：/tmp/g31_build.log；验收日志：/tmp/g31_cargo.log、/tmp/g31_tests.log、/tmp/g31_audit.log、汇总 /tmp/g31_accept.log
- 诊断实现坐标（c8128929 树）：crates/psa-cli/src/diag_registry.rs（425 条）、diag.rs（HOST_RULES 357 行；classify 258 行；fallback L900/P900/E9000 与内部 E6009 在 298–345 行；render_text 658 行；render_json 789 行）、panic_codes.rs（122 码）、main.rs（usage_fail 203 行；write_stdout/stdout_write_failed 230–257 行；read_psa_source 404 行；run 433 行；host-pipeline-failed 构造 845 行；explain 家族 2320–2685 行；SPECIAL_CODES 2293 行；report_map_error 2649 行；map_loc 2685 行）、hostdiag.rs（parse_host_output 258 行）、parser.rs（bump_depth/P064 在 193 行）、emit.rs（eerr/eerr_ctx/eerr_at 在 685–735 行；cond_code 6934 行；declare/E1028 文案 642 行）、lexer.rs（err/err_at 188–199 行）、srcmap.rs（内部错误 836/848 行）
- G-29 账本对照：/media/vdb/repro/g29/g29_ledger.md（本段在其基础上扩到全量）
