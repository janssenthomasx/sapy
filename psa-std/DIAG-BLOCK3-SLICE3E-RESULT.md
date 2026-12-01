# DIAG-BLOCK3-SLICE3E-RESULT — main.rs import 点位 7+2：块 3 收官

日期：2026-12-02。分支 diag-block3-slice3e，基线 main 94efa0c（3d 已收官）。

## 改动

- ast::Import 新增 anchor 字段（parser 在 parse_import 两处
  构造时以 import/from 关键词 anchor 填充，line 镜像 anchor.line）。
- diag::Diagnostic 新增 with_import_site(anchor)：anchor 带真
  列时 with_site_at、否则纯行，绝不编造。
- main.rs 加载器穿线：merge_imports / load_module /
  bind_from_import 的 line 参数改 anchor。原有 7 处
  with_site(line, import) 全部改 with_import_site（H010 /
  H004 / H005 / H007 / H008 / H009 / H011）；另 2 处原无
  site 的 import 失败补上 import site：H002 模块文件不可读、
  H006 模块类名碰撞。

## 验证

- cargo build 通过；cargo test -p psa-cli --no-run 编译通过；
  tests-diag ALL PASS（77 checks）。
- 运行时 JSON 实测：import 缺失模块 H002 2:1（此前无 site）、
  from-import std 模块 H010 1:1、from-import 无此名 H011 1:1、
  循环 import H004 1:1。

## 块 3 收官总账（census 524 点）

已清 517 / 524。分片：片1 364（018386d..b6029761）、片2 13、
片3 = 3a 7 + 3b 3 + 3c 64 + 3d 60（i 15 / ii 4 / iii 8 /
iv 9 / v 23，另 internal 保留 2）+ 3e import 9（7 带列 +
2 补 site）。保留 7 点，全部登记理由在案：srcmap 2（结构性
行-only）、desugar 结构性无位 2、parser fstring 子解析器
字段相对列 1、internal 不变量 3（convert_scope 计数、
binop/dyn_binop 路由——到达即编译器 bug，非用户点位）。
