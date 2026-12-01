# DIAG-BLOCK1-RESULT — psa 结构化诊断 · 第 1 块（设计 §5 + §5.3）

日期：2026-12-01。树：/media/vdb/sapy-tails @ tails（基线 5f0cfa1）。
范围：设计 ERROR-FORMAT-DESIGN 的 §5（panic 码机读总表）与 §5.3（`psa explain` 查询入口）。
未碰 emit.rs / parser.rs / lexer.rs 的逻辑；未碰 SAB；未改宿主。

## 0. 现状定性（开工前盘点）

本块三件交付物在树上都已有前人实现（diag 批 1/2 等提交），本块的工作是
按设计逐项核对、补上缺失的机械核对、修对账差异：

- psa-std/PANIC-CODES.json 已存在：由根目录 gen_panic_codes.py 从主表
  crates/psa-cli/src/panic_codes.rs 生成（rs 为主表、JSON 为发布面权威）。
- `psa explain` 已存在于 main.rs：--error-format 是全局扫描（子命令前后均可），
  基线二进制实测即合 §5.3 / §4.3，本块未改其代码、仅验收。
- 缺的是设计 §5.1 维护纪律的机械核对脚本——本块新增 psa-std/check_panic_codes.py。
- 对账发现 3 个码被源码真实发射却仍标 reserved——本块按「源码为准」转正（§2）。

## 1. PANIC-CODES.json 码数统计

- 顶层 {"version": 1, "codes": {...}}；条目字段 rule / category / cp_surface /
  summary / fix，reserved 条目另带 "reserved": true。合设计 §5.1。
- 总键数 **122**：active **114** + reserved **8**
  （reserved = 77137、77138、77139、77145、77147、77159、77179、77319）。
- 设计 §5.2 两表共 **88 行**（核心运行时 37 行 + psa-std 51 行，与设计自述
  「88 码」一致）逐条在表，rule / category 机械比对 **0 不符**；
  category 口径：核心段 "runtime-core"，psa-std 段为模块名，shared 段 "shared"。
- 设计外多出的 34 码均为设计成文后落地的增补，各有源码发射点或显式保留登记：
  核心段 77083（modenv-not-published）、77085 / 77086（fstring 两码）、
  77087（dyn-abs-pos-type）、77088（dyn-matmul-type）；struct 段 77190–77195；
  pickle 段 77310–77318（+ 77319 reserved）；http-client 段 77320–77323；
  保留占位 77137–77139、77145、77147、77159、77179。
- 与设计 §5.2 的文本级差异（均为后续落地的修订，保留现表，不回滚）：
  - 77040 fix：assert 标签已落地，文案由「the assert message becomes visible
    once the label is carried」改为已成事实的「is written to stderr before
    this panic when one was given」。
  - 77080 summary / fix：bigint M10 修订——动态 int 已任意精度，此码只管
    静态槽 / 浮点转换 / 资源界，文案随之改写。
  - 77069 fix：用设计 §5.1 样例文案（check the attribute name spelling; …），
    与 §5.2 表格单元格文案同义。
  - 77100 cp_surface：设计作「(traceback)」，非异常名；现表填 null，
    合 §5.1「无对应时 null」。
  - psa-std 段条目按 §5.1 字段定义补了 cp_surface（设计 §5.2 表格无此列）：
    有 CPython 对应异常面者填实（如 77132 → TypeError），无者 null。
- 保留码占位文案与任务口径的差异（如实注明）：现表 reserved 条目的 summary
  用信息量更大的占位文案（如 77145 / 77147 为「explicitly reserved by the
  psa_std module authors」、77137–77139 为「unassigned in the psa-std segment
  (77137-77139)」），rule 一律 "reserved"、category "reserved"、
  cp_surface / fix 为 null。未改成统一的「reserved code, not emitted」字面，
  以保留出处信息。
- 77190+ struct 段：设计成文时标 reserved-unconfirmed；其后 struct 线已落地，
  在 struct.sla 头注逐码登记 77190–77195 并真实发射，故整段按源码入实表，
  段内不再留 reserved-unconfirmed 占位；其中 77190 一条在旧表里还挂着占位，
  本块转正（§2）。

## 2. 机械核对（psa-std/check_panic_codes.py，本块新增）

脚本口径：

- 权威扫描 = crates/psa-cli/ 与 psa-std/ 的 .rs / .sla / .sa 文件，
  匹配 panic(<5 位码>) 与 panic!(<5 位码>)。
- 四项检查：① 源码有、表无；② 表有、源码无、且非 reserved；
  ③ reserved 却被源码发射；④ 主表 panic_codes.rs 与 JSON 数据一致
  （§5.1 同源规则）。任一不过即 FAIL 并逐码列名，退出码 1。
- 仓内其余 crates/* 是宿主 sla 编译器自有码域（44xxx SAB 语料 7 码、
  609xx codegen-text 运行时 3 码，共 10 码）：脚本只作 note 报告、不判 FAIL
  ——PANIC-CODES.json 是 psa 的码表，宿主码不在其登记范围（设计 §5 口径）。

初跑真实差集（修表前）：

- ①②④ 均无差异：源码发射集 114 码与表 active 集一致；rs ↔ JSON 同步
  （gen 脚本重跑零 diff）。
- ③ reserved-but-emitted：**77177、77178、77190** 三码——
  - 77177：psa-std/datetime.sla 的 __psa_datetime_td_normalize，
    归一化后 timedelta 天数越 ±999999999（CPython OverflowError 面）；
  - 77178：psa-std/datetime.sla 的 timedelta 整除 / 取模除零守卫
    （CPython ZeroDivisionError 面）；
  - 77190：psa-std/struct.sla 多处发射，struct.sla 自家头注已登记
    「77190 wrong argument type (CPython TypeError)」，表里却还留着
    整段 reserved-unconfirmed 占位。

处置（源码为准，只改表；rule / category 由我按发射点上下文拟定）：

- 77177 → rule "datetime-overflow"，category "datetime"，
  cp_surface "OverflowError"，summary "timedelta magnitude too large
  after normalization (days outside +/-999999999)"，
  fix "keep timedelta values inside the CPython range
  (days within +/-999999999)"。
- 77178 → rule "datetime-div-zero"，category "datetime"，
  cp_surface "ZeroDivisionError"，summary "a timedelta division or
  modulo by zero"，fix "do not divide a timedelta by zero"。
- 77190 → rule "struct-arg-type"，category "struct"，
  cp_surface "TypeError"，summary "argument of the wrong type"，
  fix "pass values of the documented types"（与 math / string 同族条目同文）。
- 三条均落回主表数值序位置；JSON 由 gen_panic_codes.py 重生成，
  语义 diff 核对 = 仅此三条变化，键数不变（122）。

修后复跑：**PASS**——table 122 keys (114 active, 8 reserved)；
psa 域发射 114 码；四项差集全空；主表 == JSON。

防假绿负面测试：删 JSON 中 77069 键 → 如实 FAIL 并列名（①④触发）；
把 77069 标 reserved → 如实 FAIL（③④触发）；恢复后复跑 PASS。

## 3. psa explain（§5.3）

实现现状与数据路线：main.rs 已有 explain 分发（纯数字码 / PSA-R 形 /
编译期码形均可），--error-format 为全局前置扫描，设计 §5.3 的
`psa explain --error-format=json <code>` 形态（旗标在子命令后）可直接用。
数据走编译内主表 panic_codes.rs——即 §5.3 的「内嵌」路线，未用 include_str!：
JSON 文件是发布面权威、主表是编译面权威，二者由检查脚本第 ④ 项守同步。
本块对 explain 本身零代码改动，仅实测验收；另顺手修了 panic_codes.rs
表头注释：原文误称本文件「GENERATED … do not edit by hand」，与根目录
gen 脚本自述的「rs 为主表、JSON 由它派生」矛盾，已改为真实管线说明。

实测输出（新二进制；基线二进制同三项逐字一致）：

`psa explain 77069`（rc=0）：

```
panic 77069 - attribute not found on a dynamic value (PSA-R77069)
  category: runtime-core
  CPython surface: AttributeError
  fix: check the attribute name spelling; the value may be of a different class than expected
```

`psa explain --error-format=json 77069`（rc=0，单行，合 §4.3 运行时形态）：

```
{"code":"PSA-R77069","rule":"attribute-not-found","kind":"runtime","sites":[],"message":"attribute not found on a dynamic value","hint":"check the attribute name spelling; the value may be of a different class than expected"}
```

`psa explain 77999`（rc=1，stderr）：

```
psa explain: unknown panic code 77999
```

转正三码亦可查（新二进制）：

```
panic 77177 - timedelta magnitude too large after normalization (days outside +/-999999999) (PSA-R77177)
  category: datetime
  CPython surface: OverflowError
  fix: keep timedelta values inside the CPython range (days within +/-999999999)
panic 77178 - a timedelta division or modulo by zero (PSA-R77178)
  category: datetime
  CPython surface: ZeroDivisionError
  fix: do not divide a timedelta by zero
panic 77190 - argument of the wrong type (PSA-R77190)
  category: struct
  CPython surface: TypeError
  fix: pass values of the documented types
```

## 4. 自验

- 工具链：盒上系统 cargo 1.75 读不了 lockfile v4；用 ctyun 的 rustup stable
  （cargo 1.100.0），并钉 RUSTC 为同工具链 rustc。注：该 cargo 每次运行会把
  Cargo.lock 中 psa-cli 版本 0.1.0 → 1.0.0 同步一遍（与 Cargo.toml 对齐的
  陈旧锁修正），与本块无关，未纳入提交（已 checkout 还原）。
- cargo build -p psa-cli：**18 warnings，与基线同数**（stash 对照实测两边
  均为 18，均为既有 never-used 类，本块零新增）。
- cargo test -p psa-cli：基线 **16 过 1 败** → 现 **17 过 0 败**。
  基线那 1 败 = srcmap::tests::unknown_panic_code_stays_unknown：它拿 77083
  当「未登记码」探针，而 d696d65 已把 77083 登记入表、测试未跟上。本块把
  探针换成真未登记的 77999 并在注释里注明缘由（仅测试内改动，未碰 srcmap 逻辑）。
- 正例零回退：examples/builtins1.psa 以基线二进制（改动前构建，存
  /tmp/psa-baseline）与新二进制各跑 `psa emit`，产物 5646 行，sha256 同为
  e1d133c4e4243900b84749cf4e2c5d9c66eb6a30500e502ad474b7a402cc8f75，
  cmp **逐字节一致**。

## 5. 提交

- 代码提交：**a1b6601**（分支 tails，不 push）——
  crates/psa-cli/src/panic_codes.rs、crates/psa-cli/src/srcmap.rs（仅测试探针）、
  psa-std/PANIC-CODES.json、psa-std/check_panic_codes.py（新增）。
- 本报告随其后一个提交落盘。
