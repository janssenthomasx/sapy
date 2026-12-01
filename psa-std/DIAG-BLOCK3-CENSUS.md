# DIAG-BLOCK3-CENSUS — psa 诊断列号（col）缺失点普查

日期：2026-12-01。树：/media/vdb/sapy-tails，基线 main `018386d`（块 2 已落地），
本块分支 `diag-block3`。范围：`crates/psa-cli/src` 全部诊断构造点中，
site 的 `col` 为 null（或无列）的存量。方法：逐 funnel 静态普查
（构造点按其包装函数归类，emit.rs 另按「包围函数是否有 `ctx: &mut Ctx`」细分），
并以 tests-diag 13 个钉死负例的 JSON 输出做运行时对照。

第 2 切片（desugar 组 16 点）已于同日在分支 `diag-block3-slice2`
（基线 b6029761）处置：13 点改从节点 anchor 取位、3 点逐点登记理由
保留，保留总账 160 → **147**。详见 §3 与 DIAG-BLOCK3-SLICE2-RESULT.md。

## 1. 基线总账（018386d）

| # | 构造 funnel | 构造点数 | 基线列状态 | 本块处置 |
|---|---|---:|---|---|
| 1 | emit.rs `eerr(line, msg)`，包围函数带 `ctx: &mut Ctx` | 363 | 全部 null（`Diagnostic::emit` 构造上无列路径） | **已修**（§2） |
| 2 | emit.rs `eerr`，包围函数无 ctx | 79 | 全部 null | 保留（§3） |
| 3 | emit.rs `Diagnostic::use_after_del`（经 `Ctx::check_not_deleted`，4 个调用点） | 1 构造 + 4 调用 | use/del 两 site 均 null | **已修**（§2） |
| 4 | emit.rs `Diagnostic::use_after_move`（经 `check_alive`） | 1 构造 | P0b 已带列（调用方有 span 时）；无 span 调用方 line-only | 既有行为，不动 |
| 5 | parser.rs `perr(line, msg)` | 65 | 除 `Parser::expect`（走 `parse_col`）外均 null | 保留 — parse 阶段后续切片（§3） |
| 6 | lexer.rs `err(line, msg)`（另有 `err_at` 28 点已带列） | 7 | null | 保留 — lexer 小切片（§3） |
| 7 | main.rs `.with_site(line, "import")`（模块错误附加 import 点位） | 7 | null | 保留（§3） |
| 8 | srcmap.rs `Diagnostic::emit`（segment 越界/未映射） | 2 | null | 保留 — 位置是生成侧行号，psa 列本质不可得 |
| 9 | main.rs `Diagnostic::host` | 23 | 无 site（设计如此） | 非 col 问题：CLI/IO/宿主错误本无源码点位 |
| 10 | hostdiag.rs `MappingOutcome.psa_col: None` | 2 构造 | 设计如此 | 非诊断 site：Unmapped/FunctionLevel 即「未能定点」；可映射时由 segment 填列（hostdiag.rs:806） |

合计「构造时列缺失」点位：363 + 79 + 1 + 65 + 7 + 7 + 2 = **524**。
第 1 切片修复 **364**（#1 的 363 + #3 的 1 个构造/4 个调用点），保留 160；
第 2 切片（desugar 组，属 #2 的子集）再修复 **13**，累计修复 **377**，
保留 **147**。

## 2. 本块修复面

### 2.1 `eerr_ctx` + `Ctx.diag_anchor`（#1，363 点）

- 新增 `Ctx.diag_anchor`：最近的「有 span 的包围位置」——`emit_stmt` 置为
  语句 anchor，`emit_expr` 在表达式自带 span（Name/Call/Index/Attr）时细化为
  该 span；span-less 表达式**不**降级（ast.rs 的 fallback 规则：取包围语句
  位置、语句级精度）。与源图用的 `anchor` 完全分离：segment 位置与
  Precision 一律不动（`emit_expr` 对 span-less 表达式把 `anchor` 降为
  col=0/LineOnly 的既有行为不变——这正是不能直接读 `anchor` 的原因）。
- 新增 `eerr_ctx(ctx, line, msg)`：`diag_anchor` 非 synthetic、同 line、
  col ≥ 1 三条件全真才 `with_col`。守卫即契约：跨行（多行构造）、
  synthetic、列缺失一律保持 line-only，**绝不编造列**。
- 363 个构造点机械转换 `eerr(` → `eerr_ctx(ctx, `（包围函数签名含
  `ctx: &mut Ctx` 为判据；转换后完整编译通过、零回退点——每个转换点
  的 ctx 在域内由 rustc 验讫）。警告数与基线同为 18，无新增。
- 运行时实证（JSON，修复后）：undefined_var 1:**7**（Name span）、
  missing_arg 4:**7**（Call span）、powexp 2:**1**（语句级，BinOp 无 span）、
  unknown_kwarg 4:**7**、multi_value 4:**7**、nonliteral_default 7:**7**、
  dyn_rebind 7:**1**。人读格式同步带列与 caret（`:1:7` + `^`）。

### 2.2 use-after-del 双点位带列（#3）

- `Ctx.deleted` 由存行号改为存 `del` 语句的 `SourceAnchor`；
  `Diagnostic::use_after_del` 改收完整 `Site`（与 use_after_move 同形）。
- use 点：`emit_expr` 的 Name 臂传 span.start；其余 3 个调用点（std 对象
  方法/命名空间，无自有 span）走 `diag_anchor` 同守卫回退。
- 实证：use_after_del 负例 sites = [3:**7** use, 2:**1** del]（基线均 null）。

## 3. 保留面与理由（160 点）

- **emit 无 ctx 帮手函数 79 点**：其中 Emitter 帮手 46（emit_binop 12、
  ensure_fn 5、build_class_registry 5、method_callable_id 4、fn_val_code /
  closure_val_code / unbox_code 各 3、take_site / box_code /
  emit_isinstance_check / handler_cond 各 2、site_value / emit_async_def /
  emit_dyn_binop 各 1）——这些函数在存储的 def/值上工作、被多处调用，
  构造点本身没有当前发射位置；硬塞列只能靠改签名穿线，属于下一切片的
  span-threading 改造。钉死负例实证：missing_arg_positional（PSA-E3010）
  的构造点正在此组（签名推断函数，无 ctx），其 site 至今 null，
  cases.txt 保持 `4:error` 行级钉法。闭包转换/desugar 组 16
  （convert_scope 10、convert_function 2、rewrite_stmt 3、rewrite_expr 1）
  在任何 Ctx 存在之前跑 AST，节点 anchor 尚在但修复形态不同（从节点取
  anchor 而非 Ctx）——**第 2 切片已处置**（分支 `diag-block3-slice2`，
  DIAG-BLOCK3-SLICE2-RESULT.md）：新增 `eerr_at(Option<SourceAnchor>)`
  （与 eerr_ctx 同守卫：synthetic / col = 0 / 无 anchor 一律不给列），
  13 点改从节点 anchor 取位（声明类 5 点经 `declared_anchor` 按
  collect_declared 同序遍历找回声明语句；match 捕获 1 点经
  `match_capture_anchor` 找回 match 语句；嵌套 def 2 点与子作用域
  resolves-nowhere 1 点用 `Func::anchor`；convert_function 2 点用
  `Func::anchor`；rewrite_stmt 的 del 1 点用语句 anchor、def 错位
  1 点用 `Func::anchor`）。3 点保留 null，逐点理由：其一
  convert_scope 的 site count mismatch（内部遍历发散不变量，作用域
  整体无单一肇事节点，给任何节点位置都是编造）；其二 rewrite_stmt
  的 PublishModEnv 内部错（该节点由 convert_scope 以 synthetic
  anchor 构造、无用户源码位，已改走 `eerr_at(Some(anchor))`、由守卫
  结构性保持无位）；其三 rewrite_expr 的 MethodCall 捕获变量错
  （`Expr::MethodCall` 节点本身无 span、obj 只是字符串，包围语句
  anchor 未穿线进 rewrite_expr——属 span-threading 形态，留待后续
  切片）。desugar 组运行时实证（JSON，基线 b6029761 → 修复后）：
  param+global 0/null → 2:5、nonlocal 无绑定 0/null → 2:5、
  global+nonlocal 0/null → 2:5、模块级 nonlocal 0/null → 1:1、
  del 捕获变量 5/null → 5:5、参数默认值 lambda 1/null → 1:1；
  tests-diag 新增 desugar 段钉死 param_global `2:5:error`
  （基线二进制下该钉 FAIL、修复后 PASS）。程序级 3（emit_program_with_map 的重复 def/class，
  节点有 Stmt::anchor 可用，属可做的小跟进）。另 14 点为普查脚本把
  生成代码模板串误判为函数名（`__psa_*` 7）与包围判定失败（7），
  实体同属帮手/代码生成组，处置相同。
- **parser `perr` 65 点**：parser 当前 token 自带列，但每个构造点的
  「肇事 token」不同（current / peek / 保存的 token，aline/hline/cline
  即其痕迹），须逐点判定后穿线，是 parse 阶段独立切片。钉死负例实证：
  chain_call（PSA-P054）site 至今 null（同卷 expected_colon 经 expect
  已带列 1:9）。
- **lexer `err` 7 点**：lexer.rs:367（bad float literal，tok_col 在域内，
  一行可修）、866、1148/1159/1170/1182/1232（f-string 组，列在
  start/当前扫描位置，须逐点核）。与 `err_at` 28 点已带列相比是小尾巴，
  留作 lexer 小切片一次清。
- **main.rs import 点位 7 点**：模块加载层只穿行号；import 语句的 anchor
  在 AST 里存在，但加载器消费的是 line-only 视图，须改加载器接口。
- **srcmap 2 点**：错误对象是生成侧 segment/行，psa 列本质不可得，
  编造即造假，永久保留 line-only（其 JSON 里 line 本身即生成行）。

## 4. 钉死负例列状态对照（tests-diag 13 例，JSON sites）

基线 null 的 emit 点位共 10（use_after_del×2、missing_arg、
missing_arg_positional、unknown_kwarg、multi_value、nonliteral_default、
undefined_var、dyn_rebind、powexp）→ 本块后仅 **missing_arg_positional**
1 个仍 null（理由见 §3）。parse 的 chain_call 仍 null（parse 切片）。
lex 的 bare_bang（1:9）、use_after_move（3:7/2:6）基线即有列，不变。
