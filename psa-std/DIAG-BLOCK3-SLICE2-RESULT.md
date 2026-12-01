# DIAG-BLOCK3-RESULT — psa 结构化诊断 · 第 3 块第 2 切片（desugar 组列号）

日期：2026-12-01。树：/media/vdb/sapy-tails，分支 `diag-block3-slice2`
（基线 b6029761 = sapy main，第 1 切片已落地）。未推远端、未合 main，
待主会话核验落地。普查全文见 DIAG-BLOCK3-CENSUS.md（同目录，§3 已同步
本切片处置）。

## 1. 范围与结论

块 3 遗留：闭包转换/desugar 组 16 点（convert_scope 10、convert_function 2、
rewrite_stmt 3、rewrite_expr 1）在任何 Ctx 存在之前跑 AST，第 1 切片的
eerr_ctx 形态用不上。本切片按普查处方从 AST 节点自身取 anchor：**13 点**
改出真实行列，**3 点**逐点登记理由保留 null（见 §3）。保留总账 160 → **147**。
其余组（parser perr 65、lexer err 7、main import 7、srcmap 2、emit 无 ctx
组其余 66）未碰。gen_registry 与 psa-std 负例 harness 两件存量事项不在
本切片范围，未碰。

## 2. 改动

- `crates/psa-cli/src/emit.rs`：
  - 新增 `eerr_at(anchor: Option<SourceAnchor>, msg)`：守卫与 `eerr_ctx`
    同纪律——synthetic（line 0）不给位、col = 0（lambda 的 line-only 位）
    只给行、无 anchor 保持无位；绝不编造。
  - 新增 `declared_anchor` / `match_capture_anchor` 两个找回器：分别按
    `collect_declared` / `walk_stmts_match_captures` 的同序遍历，从 body
    里找回声明语句 / match 语句的 anchor（找不到返回 None，调用点保持
    无位）。
  - 逐点转换（函数级）：
    - convert_scope：声明检查 5 点（both global+nonlocal、param+global、
      param+nonlocal、模块级 nonlocal、nonlocal 无绑定）经
      `declared_anchor` 指向声明语句；嵌套 async def、嵌套 generator def
      2 点用 `Func::anchor`；子作用域 resolves-nowhere 内部错用子
      `Func::anchor`（进 convert_function 前留存 `site_anchor`；lambda
      子作用域 anchor 为 col 0，按守卫只给行）；match 捕获 cell 变量
      1 点经 `match_capture_anchor` 指向 match 语句。
    - convert_function：参数默认值含 lambda、捕获函数参数名 `__psa_env`
      2 点用 `Func::anchor`（def 关键字位）。
    - Rw::rewrite_stmt：del 捕获/global/nonlocal 变量 1 点用 Del 语句
      anchor；def site 错位内部错用 `Func::anchor`；PublishModEnv 内部
      错改走 `eerr_at(Some(anchor))`（节点 synthetic，守卫保持无位，
      见 §3）。
  - 未改：convert_scope 的 site count mismatch、Rw::rewrite_expr 的
    MethodCall 捕获变量错（理由见 §3）。
- `crates/psa-cli/tests-diag/`：
  - 新增 `desugar_cases.txt` + `cases/neg_param_global.psa` /
    `cases/ok_param_global.psa`；`run_tests.sh` 新增
    `check_one_negative_nohint` 与 desugar 段：该组消息未注册
    （PSA-E9000，按设计无 hint），只钉 code/kind/精确 site（含列），
    不套 hint 断言。
  - 钉法：param_global = PSA-E9000 / emit / `2:5:error`。

## 3. 保留 null 的 3 点（逐点理由）

- convert_scope site count mismatch：内部遍历发散不变量，作用域整体
  无单一肇事节点，给任何节点位置都是编造——保持无位。
- rewrite_stmt PublishModEnv：该语句由 convert_scope 以 synthetic
  anchor 构造（line 0），本无用户源码位；已改走 `eerr_at`，由守卫
  结构性保证无位（将来该节点若带真 anchor 会自动得位）。
- rewrite_expr MethodCall 捕获变量：`Expr::MethodCall` 节点本身无 span
  （obj 只是 String），包围语句 anchor 未穿线进 rewrite_expr——属
  span-threading 形态，留待后续切片。

## 4. 门禁（rustup cargo 1.94.0）

- `cargo build -p psa-cli`：通过，警告 18 = 基线 18（两处 unused `line`
  警告均在未改动区，名字集未变）。
- `cargo test -p psa-cli`：**26/26 PASS**。
- `tests-diag/run_tests.sh`（PSA=target/debug/psa）：**ALL PASS
  （77 checks）**（第 1 切片 74 + 新增 desugar 段 3）。同一 harness 以
  基线 b6029761 二进制跑：仅新增 desugar json 一项 FAIL（site 0/null），
  其余全过——fail-before / pass-after 成立，且无其他钉死行为漂移。
- `psa-std/check_panic_codes.py`：**PASS**（`tests-diag/check_panic_table.py`
  亦 PASS）。

## 5. 运行时实证（JSON sites，基线 b6029761 → 本切片）

- param + declared global：0/null → **2:5**（新增钉死负例）
- nonlocal 无绑定：0/null → **2:5**
- both global and nonlocal：0/null → **2:5**（global 声明语句）
- 模块级 nonlocal：0/null → **1:1**
- del 捕获变量：5/null → **5:5**
- 参数默认值 lambda：1/null → **1:1**

人读格式同步带列与 caret（`error[PSA-E9000] ... --> case.psa:2:5` +
源码行 + `^`）。

## 6. 剩余（下一切片候选，按 CENSUS §3）

- parser `perr` 65 点穿线（chain_call 为钉死实证）；
- emit 无 ctx 组其余 66 点（帮手 46 + 程序级 3 + 模板/包围误判 14 +
  desugar 保留 3），span-threading 形态（E3010 在此组；本组保留的
  MethodCall 1 点同属此形态）；
- lexer `err` 7 点、main import 点位 7 点；
- srcmap 2 点永久保留（生成侧行号，psa 列本质不可得）。
