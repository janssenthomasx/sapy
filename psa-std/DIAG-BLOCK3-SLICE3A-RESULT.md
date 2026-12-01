# DIAG-BLOCK3-SLICE3A-RESULT — lexer err 7 点带列

日期：2026-12-02。分支 diag-block3-slice3，基线 main 0ceb49e。
范围：DIAG-BLOCK3-SLICE3-FRAME.md 批 3a（census §3 lexer 组 7 点）。

## 改动（crates/psa-cli/src/lexer.rs）

- 367 bad float literal：err -> err_at(tok_line, tok_col, src)，tok_col
  即该数字 token 自身起始列，与同函数 radix 组既有口径一致。
- 866 octal escape > \377：err -> err_at(start_line, start_col, src)，
  与同函数 \xNN 等兄弟错误同口径（指字面量起始列）。
- f-string 组 5 点：split_fstr_field 新增 field_col（字段起始字符列，
  调用方以 col_at(src, start) 给出）与 src 两参数；parse_conv_tail
  新增 conv_col（转换字符列 = field_col + field[..at+1] 字符数）。
  - empty {} 两点（无 marker / marker 前表达式为空）：列 = field_col。
  - invalid conversion：列 = conv_col（肇事转换字符本身）。
  - expected : or } after conversion：列 = conv_col + 1。
  - debug field tail 错：列 = field_col + tail 起始字符偏移。
  全部列均由真实源码位置计算，无一编造。

## 验证

- cargo build 通过（rustup 1.94.0）；tests-diag ALL PASS（77 checks）。
- 运行时 JSON 实测（修复后二进制，基线下同点位 col 均为 null）：
  octal 1:6、empty {} 无 marker 1:8、empty {} marker 分支（{:8}）1:8、
  invalid conversion（{x!q}）1:10、after conversion（{x!rx}）1:11。
- 构造验证 2 点（运行时不可达，只验代码路径与列来源成立）：
  bad float（扫描文本恒为合法 f64 语法，parse 不会失败）；
  debug tail 错（扫描器 marker 门只在 = 后为 } / ! / : 时记录 marker，
  tail 恒空或以 ! / : 开头，该 else 分支结构性不可达）。
- tests-diag 现有 cases 未覆盖上述 lex 点位（缺口登记，不在本批扩）。

块 3 总账：已清 377 + 7 = 384 / 524，保留 140（3b 3 + 3c 65 +
3d 61 + 3e 7 + 永久保留 4）。
