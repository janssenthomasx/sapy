# 通用差分结果门

仅用 Python 3.9+ 标准库；将本目录文件原样放入各仓的 `tools/diff_gate/` 即可。此门**校验收据，不运行编译器、不生成真值**。先由各仓自己的 harness 独立运行源语言真值和候选程序，再写收据并调用：

```sh
python3 tools/diff_gate/diff_gate.py --manifest expected.json --results receipts/observed.jsonl
python3 -B tools/diff_gate/test_diff_gate.py
```

**清单**：UTF-8 JSON 非空数组，例如 `["integer-add", {"case_id":"syntax-reject"}]`。ID 是非空字符串、不能带首尾空白或 ASCII 控制字符；同一个 suite 内只出现一次。只使用对象里的 `case_id`。清单应由已评审语料确定，不从候选运行结果回填。

**收据**：UTF-8 JSONL，每个非空行是一个对象，一个预期 ID 正好一行。最小例子：

```jsonl
{"case_id":"integer-add","outcome":"match","phases":[{"name":"oracle-run","returncode":0},{"name":"candidate-run","returncode":0}],"oracle_stdout_path":"integer-add.ref","candidate_stdout_path":"integer-add.actual"}
{"case_id":"syntax-reject","outcome":"expected_reject","phases":[{"name":"candidate-check","returncode":1,"expected_returncode":1}]}
```

- 绿态：`match`、`expected_reject`（由调用者对照预期的拒绝阶段和诊断类；此门不会自行认定拒绝是否合理）。具名红态：`mismatch`、`silent_accept`、`false_reject`、`unsupported`、`trap`、`timeout`、`tool_error`、`blocked`、`not_run`。没写、未知、任何红态均失败。
- 可选 `phases` 是列表，条目有唯一 `name`、整数 `returncode`，可选 `expected_returncode`（默认 0，必须非负）。预期非零必须显式标出，信号退出不靠“预期任意非零”混过。
- `oracle_stdout_path` / `candidate_stdout_path`、`oracle_stderr_path` / `candidate_stderr_path` 各自成对可选。相对路径相对于 JSONL 的父目录；真实文件必须位于该目录内。按原始字节比较，不改变换行、编码、NUL 或尾部空白。不应在打算用稳定诊断类比较的语料里同时要求两端原始 stderr 相等。路径都没提供时，门不声称字节已实核。
- 退出 0：清单非空、所有 ID 一一覆盖且所有已提供结果为绿。退出 1：缺失、重复、意外项、输入数据无效或差分失败，诊断打印至 stderr。参数错误由 argparse 返回 2。没有‘更新成功预期’命令，也不删除失败项。

## 可选：运行已评审的编译器测试定义

`run_cases.py` 只接受调用者编写并审过的 config。不把外来 JSON 当命令执行。它不提供联网功能或隔离沙箱；需要禁网、受限权限或宿主资源配额时，在 CI 层设置。命令直接使用 argv 列表，不经过 shell 或拼接；相对路径按**调用时的项目目录**处理。

```sh
python3 tools/diff_gate/run_cases.py --config cases.json --out 新建或空的收据目录
python3 -B tools/diff_gate/test_run_cases.py
```

`cases.json` 是同一 suite 的非空数组。例如两个 `python3` 进程分别扮演真值与候选：

```json
[{
  "case_id": "integer-add",
  "oracle": ["python3", "-c", "print(6 * 7)"],
  "candidate": ["python3", "-c", "print(40 + 2)"],
  "oracle_exit": 0,
  "candidate_exit": 0,
  "compare_stdout": true,
  "compare_stderr": false,
  "timeout_s": 30,
  "oracle_phase": "source_check",
  "candidate_phase": "run"
}]
```

除 ID 和命令外其余字段均可省略，默认如例，阶段默认名为 `oracle_run` / `candidate_run`。生成的 `expected.json` 只取自预先审过的配置，不由观察生成；`observed.jsonl` 保留每项和独立 raw streams，再由同一个差分门复核。0 通过，1 候选语义不符或意外退出，2 配置/基础设施失败、真值未达到预先约定状态或超时，2 不宣称差分已完成。退出码相符只表示 `match`；如需专门判断语法拒绝类，先由各端的具名诊断 harness 判定 `expected_reject`。跨阶段构建和运行可调用仓内已评审的单个 driver，再由该 driver 自己管理临时构建输出。

## 此仓的本地原生回归

在本仓根目录运行 `python3 -B -m unittest discover -s tools/diff_gate -v` 验证门本身。
工具链准备好后执行 `python3 -B tools/diff_gate/run_chain.py --out /path/to/new-output-dir`。
`native-suite.json` 固定了 case_id、源程序、独立真值和真实候选程序的阶段。
日志目录必须是新的或空的；脚本保留各阶段 stdout/stderr，默认逐字节比较
两端运行 stdout。这个用例也比较运行 stderr，且显式要求退出码正确。
软件缺失、超时、构建或运行失败都计为非绿，而非误报测试通过。
命令由 argv 数组定义，不经过 shell。

工具命令需要在 PATH 上，或以 suite 中的 `@env:变量:默认命令` 指定绝对路径。
本仓覆盖 **valid-integer-separator**、**dynamic-numeric-comparison**、
**dynamic-numeric-boundaries**、**unicode-empty-needle-count**、
**dynamic-decimal-text**、**unicode-rfind**、**unicode-rfind-bounds**、
**stdlib-bisect-readonly**、**static-bool-abs**、**plain-text-escapes**、
**range-bound-order**、**range-terminal-break**、**range-continue**、
**range-literal-step**、**reordered-keyword-call**、
**keyword-ordered-list-borrow**、**direct-call-staged-order**、
**adjacent-text-literals**、**trailing-fixed-calls**、
**static-int-statement-conditions** 和 **simple-statement-semicolons**。动态比较语料
覆盖 2⁵³ 附近、i64 边界与 bigint、正负的小数、无穷大、NaN 与数值键。
空子串计数语料覆盖多字节码点、组合标记、ASCII 和空文本；它不是 Unicode 大小写规则验收。
反向查找覆盖首尾/重叠匹配、多字节码点、组合标记、空/缺失子串、
ASCII、接收者先于参数且各只求值一次，以及类自有方法。
边界语料还对照位置参数 `str.rfind(needle, start[, end])`，覆盖负数、
裁剪后的末端、越界起点、空区间和 bool/i64/bigint。显式 `None` 与省略
边界相同：起点默认 0，终点默认码点长度；负数与 `None` 可以混用。
自定义 `__index__` 对象仍在支持范围之外，不会被转换为默认值。
只读 bisect 对照重复值、左右边界、默认及显式 `hi=None`、右侧别名、
空元组和正常 UTF-8 字符串查找；动态容器和直接列表字面量是样例，
不宣称静态列表隐式装箱、原地插入或 `key=` 支持。
静态布尔 `abs` 对照整数 0/1、函数副作用仅发生一次、循环条件按次求值，
并保留静态 int/float 对照；它不扩大动态值的 `abs` 范围。
普通文本字面量对照固定宽度十六进制转义、Unicode 码点、常用控制字符、
三引号、原始字符串及字节串对照；不宣称 f-string 或 Unicode 名称转义支持。
相邻文本对照不同引号、原始文本、Unicode、括号内跨行和注释、函数首句和默认值、
匹配模式以及逗号边界；不扩展 bytes、f-string 拼接或文档字符串反射。
`for ... in range(...)` 对照单/双参数、空区间和 `else`，验证起点先于终点、
每个参数只求值一次，包括条件表达式、赋值表达式，以及嵌套循环中的动态整数。
末尾 `break` 样例另外验证空/正常耗尽与中断时不同的 `else` 路径、
嵌套循环各自的控制转移、循环后语句、修改循环变量不影响迭代，以及 i64 末端。
直接 `continue` 样例区分终止本轮、打断整轮循环和正常耗尽，覆盖嵌套循环和
内层 `else` 指向外层范围循环的控制转移，不扩大 `try`/`with` 或通用 for-each 的范围。
`range` 的字面步长对照升序、降序、尾逗号、半开和空区间、i64 两端、
起点/终点副作用和 `break`/`continue`。这不包含变量步长、非内建 `range`、
推导式或独立的 `range` 值。
固定签名的关键字实参重排对照副作用顺序、单次求值、位置实参、默认值、
赋值表达式、嵌套调用、短路和循环条件；另对照保留实名静态列表的自动借用。
即使形参槽没有重排，固定直接调用中靠后的独立条件或赋值表达式也不能提前求值。
对应语料覆盖位置实参、同序关键字、混合调用、外层副作用、循环体和短路；不宣称
覆盖任意复合实参或改变 while 条件的限制。
固定参数定义和普通名称调用的尾逗号对照缺省值、位置/关键字、跨行和嵌套调用，
并保留关键字重排和条件实参的已验求值顺序。它不新增实参数量或改变方法调用语法。
语句整数条件对照零与负数、`elif` 的跳过、`while` 逐轮再求值、`break`/`continue`
和 `else`，以及既有整条件海象和外部变量更新。不扩大其他条件位点或真值协议。
分号对照同一逻辑行上的语句顺序、可选尾分号、注释与括号跨行、一行条件/循环 suite
及函数内返回；不新增复合语句，也不把任何语句移到原有分支之外。
十进制文本语料对照变量、函数返回和字面量，覆盖符号、首尾 Unicode 15.0
White_Space、单下划线、前导零和 i64/bigint 边界。非 ASCII 数字仍不在
字面量折叠或运行时转换范围内，并非 CPython 拒绝。
首尾空白全集、无效文本及上述数字边界，可用同一工具配置单独核验：
`python3 crates/psa-cli/tests-diag/test_dynamic_int_text.py`。
静态整数 `and/or` 对照返回所选操作数、左侧只算一次、右侧短路、负数/i64
下界、嵌套与优先级、函数实参和循环条件；只覆盖能留在原位置的已知 i64 表达式，
不改变 Bool/Dyn 或有外围准备代码的其他表达式路径。多实参和格式化打印
先绑定整数运算的结果，再交给原有打印路径。
静态整数打印求值顺序语料对照多实参和普通 f-string 的整数插值：所有
操作数先按源顺序各求值一次，然后才输出任意片段。语料涵盖文字前缀、
分隔、嵌套直接调用和循环分支；不改变自定义打印关键字、动态/所有权、
格式规格、异常或需外围准备代码的旧路径。
静态整数加减乘的右侧三元对照左值先于布尔选择器、只求值选中的整数分支、
左右各一次，以及嵌套位置和此前的纯左值及整数选择器路径。三元内部需准备、
提升、重绑定或移动所有权的其他形态不因此开放。
静态整数加减乘的右侧原位布尔转换对照内建 int 将 True/False 精确转为
1/0，静态左值先求值且两侧各一次；另对照用户同名函数、纯值和独立转换。
只覆盖能够在原位置求值的已知 Bool，不扩展动态转换或其他内建参数形式。
同一原位 Bool→int 转换还对照全显式位置实参的固定 i64 调用：
前面的已知 i64 实参先求值，后续纯 i64 名称或字面量不引入外围准备。
语料含三个实参、真假、未执行分支和同名用户函数；不扩展默认值、
关键字、动态或所有权路径。
首次调用的返回值证明只接受单个 `return`，值来自已知 i64 形参、字面量
和已有受检的负号、加、减、乘。记录和复核预期签名，不改变类型推断；
首调用、Bool 源中同型签名的推断以及其他直接调用控制均独立对照。
C05 原始烟测保留源码 SHA-256：独立入口的裸内建基本类型注解（参数、
返回、带初值的顶层变量）只接受不可观察注解元数据的闭合直接程序。
新增对照验证实参/返回值不会被注解转换，默认值、关键字副作用顺序不变。
导入、遮蔽、嵌套注解、类型表达式和元数据反射不在范围内。
直接普通过程完成后作为内建 print 的唯一值参数时，对照先执行过程，
再打印 Python 的 None，不打印 ABI 的占位零。独立对照含已知标量实参、
裸 return、真实零、显式 None 和丢弃结果，不扩大其他 void 值位点。
静态 SLA 数值转换与容器的 NaN 身份语义不在此门内。
应锁定实际的源语言版本、被测前端、SLA、SA 与 sa_std；这些是可复跑的最小回归例，
不代替相应前端已有的语言回归和多平台矩阵。
