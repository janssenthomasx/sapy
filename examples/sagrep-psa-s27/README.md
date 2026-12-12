# PSA sagrep S27 | 仅供复测

这是 Linux x86-64 的**有界测试候选**，不是通用 grep 或已验收版本。基于 [sapy P52](https://github.com/janssenthomasx/sapy/commit/9ff2752c20e69a99a85f732c85f14a8d4f6eea45)，同事的[交付版](https://github.com/layola13/sapy/blob/18af5dc368ab75abbc2b12c36b83c890ecf1342e/sagrep-psa-xiaomao/work/sagrep.psa)仅作来源对照。这里的 `case.psa` 是另写的受限输入示例，不是原件复现，不改变原有授权或署名。

## 同事如何复测

在干净目录使用 Rust/Cargo 1.100.1、Zig 0.17.1、LLVM 14、ICU 74、Python 3.12.16。将 [SCI ca28dc0f](https://github.com/layola13/sci/tree/ca28dc0f160e1bc2211a0badae6b26ecb5deff2c) 及 [SLA a274cb8a](https://github.com/layola13/sa_plugin_sla/tree/a274cb8a2dbd431acf975f80865814011b26330a) 配套编译安装，使用其 `sa`、Zig `sla`、标准库及对应插件；让链接器能找到配套库。先设置 `SCI_ROOT` 和 `SLA_ROOT` 为两个源码根的绝对路径，并让上述程序在 PATH 中优先。以下从本仓库根执行：

```sh
set -eu
export LC_ALL=C TZ=UTC SA_EXE="$(command -v sa)" PSA_SLA="$(command -v sla)"
export SA_STD_DIR="$SCI_ROOT/sa_std" SLA_STD_DIR="$SLA_ROOT/sla_std" SLA_NO_FRESHNESS_CACHE=1
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 RUSTFLAGS="-C debuginfo=0"
cargo build --frozen --offline -p psa-cli --bin psa
PSA="$PWD/target/debug/psa"
cd examples/sagrep-psa-s27
"$PSA" check case.psa --checked-input --no-cache
"$PSA" build-exe case.psa --checked-input --no-cache -o native
```

实测源码 SHA-256 `2e78dd0675311bf9ac18bca0060286ed62eaa56689bf295e6b7ca048bcb2ec59`，当次 ELF `791dd5d0170b1208008885749705c1fff17c077d5bb850712a23e5067147ff01`。不承诺不同环境逐字节重建。输入编译路径必须显式选择；同一前端另包含四种早期有界模式、诊断及帮助，并为普通顶层可证明的 `SystemExit(0/1/2)` 增加有限退出码处理，后者不依赖输入选项。

### 只读合成样例

从上述示例目录，用 Python 正常模式在私有临时目录创建**唯一一个** 100,000,000 字节普通文件。保留 [SCI 精确只读授权](https://github.com/layola13/sci/blob/ca28dc0f160e1bc2211a0badae6b26ecb5deff2c/docs/host-authority.md#L198-L223)，不授权目录或其他文件。以下仅演示高命中计数，不计时。

```python
import json, os, pathlib, subprocess, tempfile
exe = pathlib.Path("native").resolve(strict=True)
miss = b"0123456789 lorem ipsum dolor sit amet, consectetur adipiscing elit. 1234567890"[:79].ljust(79) + b"\n"
hit = b"needle-xyz" + miss[10:]
with tempfile.TemporaryDirectory() as work:
    path = pathlib.Path(work) / "input.txt"
    with path.open("xb") as dst:
        block = (hit + miss) * 5000
        for _ in range(125):
            dst.write(block)
    assert path.stat().st_size == 100_000_000
    with path.open("rb") as src:
        env = dict(PATH="/usr/bin:/bin", LC_ALL="C", TZ="UTC")
        env["SA_POLICY_JSON"] = json.dumps({"permissions":{"fs":{"mode":"allow-list","read":["input.txt"],"write":[]}}})
        env["SA_POLICY_READ_FDS"] = str(src.fileno())
        proc = subprocess.run([exe, "-F", "-c", "--", "needle-xyz", "input.txt"],
                              cwd=work, env=env, pass_fds=(src.fileno(),),
                              capture_output=True, timeout=30)
        assert (proc.returncode, proc.stdout, proc.stderr) == (0, b"625000\n", b"")
```

## 复测边界与单机结果

- [固定验证器](https://github.com/layola13/sala/blob/68746271dc67833abac27f6df518f27f5acc66fd/demos/asm/verify.py#L12-L122) 46 项按同一 ELF 分列：7 项原样符合，26 项仅在另传精确文件许可时符合，1 项空参数仅有诊断（无法定位丢失参数），12 项阻塞未运行（路径状态 3、递归/链接 7、清单 2）。原启动器不传读描述符，不能把条件结果算成原样通过。拒绝不能假作文件不存在。
- 仅支持案例中明确检查的选项、ASCII 输入与长度，不是任意 Python I/O。普通默认上限 262,144 B；示例部分单文件分支显式选 16 MiB，指定的 `input.txt` 分支选 100,000,000 B，多文件不扩。不是文件沙箱。
- **正式 8 格没有一格取得验收。** 仅复用[原前四种合成负载](https://github.com/layola13/sala/blob/68746271dc67833abac27f6df518f27f5acc66fd/demos/asm/verify.py#L198-L232)做条件试测。Linux Xeon Platinum 8573C，进程可见 9 个逻辑 CPU。对照 [bgrep 0.1.7](https://blood-lang.org/releases/bgrep/v0.1.7/SHA256SUMS.txt) x86-64，ELF SHA-256 `e1aa45f3da3e555dc3f527d966c91f3a3d182172fea065641beec6cd7240e8a7`。
- 两方先逐字节比对标准输出、标准错误及退出码。基准参数 PSA `-F`，bgrep `-F --no-config --no-unicode --color=never --no-heading`，后接各格选项、`--`、模式及 `input.txt`。低/高每 10,000/2 行首行命中，忽略大小写模式为 `NEEDLE-XYZ`。两方计时外各传同一输入的一个只读描述符：PSA 校验该授权，bgrep 自行按文件名读。只轮换两个进程，计时涵盖进程启动至退出，输出经同一 `dd` 管道消费；每方每格预热一次，再交错 15 次。

|100 MB，毫秒中位数|PSA|bgrep|
|---|---:|---:|
|低命中|1747.610|14.981|
|高命中|1900.228|104.745|
|高命中 -c|1068.917|15.573|
|高命中 -i|1887.243|108.130|

四格均未达到比 bgrep 至少快 2% 的标准。bgrep 自身按先后分组的中位差相对全体中位为 15.5% 至 33.9%，不宜用本机这组试测判定微小优势。未跑目录性能。
