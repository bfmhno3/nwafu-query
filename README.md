# nwq — 西农通知公告检索

汇总西北农林科技大学学校主站、职能部门和各学院的通知公告，提供比官网搜索更强的命令行检索（布尔、短语、字段、日期区间、正则、附件）。

## 状态

pre-alpha，功能按 [docs/design.md](docs/design.md) 的路线图推进。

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
