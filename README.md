# nwq — 西农通知公告检索

汇总西北农林科技大学学校主站、职能部门和各学院的通知公告，提供比官网搜索更强的命令行检索（布尔、短语、字段、日期区间、正则、附件）。

## 状态

pre-alpha，功能按 [docs/design.md](docs/design.md) 的路线图推进。

## 安装

### 预编译二进制

从 [Releases](https://github.com/bfmhno3/nwafu-query/releases/latest) 下载：

| 文件 | 平台 |
| --- | --- |
| `nwq-x86_64-unknown-linux-musl.tar.gz` | Linux x86_64，静态链接，任意发行版 |
| `nwq-aarch64-unknown-linux-musl.tar.gz` | Linux aarch64，静态链接，任意发行版 |
| `nwq-x86_64-unknown-linux-gnu.tar.gz` | Linux x86_64，需 glibc ≥ 2.35 |
| `nwq-aarch64-unknown-linux-gnu.tar.gz` | Linux aarch64，需 glibc ≥ 2.35 |
| `nwq-x86_64-pc-windows-msvc.zip` | Windows x86_64 |
| `nwq-aarch64-pc-windows-msvc.zip` | Windows ARM64 |

暂不提供 macOS 二进制，macOS 用户请用 cargo 或 Nix 安装。

Linux：

```sh
target=x86_64-unknown-linux-musl
base=https://github.com/bfmhno3/nwafu-query/releases/latest/download
curl -LO "$base/nwq-$target.tar.gz" -LO "$base/SHA256SUMS"
sha256sum --ignore-missing -c SHA256SUMS
tar -xzf "nwq-$target.tar.gz" nwq
install -Dm755 nwq ~/.local/bin/nwq
```

Windows（PowerShell）：

```powershell
$target = "x86_64-pc-windows-msvc"   # ARM64 用 aarch64-pc-windows-msvc
$base = "https://github.com/bfmhno3/nwafu-query/releases/latest/download"
Invoke-WebRequest "$base/nwq-$target.zip" -OutFile nwq.zip
Invoke-WebRequest "$base/SHA256SUMS" -OutFile SHA256SUMS
(Get-FileHash nwq.zip -Algorithm SHA256).Hash.ToLower()   # 与 SHA256SUMS 中对应行比对
Expand-Archive nwq.zip -DestinationPath "$HOME\nwq"
$p = [Environment]::GetEnvironmentVariable("Path", "User")
[Environment]::SetEnvironmentVariable("Path", "$p;$HOME\nwq", "User")   # 重开终端生效
```

### Cargo

```sh
cargo install --locked --git https://github.com/bfmhno3/nwafu-query nwq
```

需要最新 stable Rust；指定版本加 `--tag vX.Y.Z`。

### Nix

```sh
nix profile install github:bfmhno3/nwafu-query
nix run github:bfmhno3/nwafu-query -- s 奖学金
```

安装后先运行 `nwq sync` 下载索引。

## 当前可用

```sh
nwq sync                            # 下载最新的预构建索引
nwq crawl --src cie --max-pages 1   # 抓取信息工程学院第 1 页到本地索引
nwq status                          # 查看索引状态
nwq s 奖学金 -研究生 after:2026-09
nwq s 't:推免 OR t:保研' --kind college
nwq s ext:xlsx 名单 --src cie --format json
nwq s '/第[一二三]轮/' src:jiaowu
nwq show <ID>                       # 显示通知全文与附件
nwq open <ID>                       # 在浏览器中打开原文
nwq sources                         # 列出已收录的来源
```

## 开发

```sh
nix develop
just setup
just check
```

详见 [AGENTS.md](AGENTS.md)。

## 许可证

MIT
