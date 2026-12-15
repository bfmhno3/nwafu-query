# nwq 设计文档

## 1. 目标

汇总学校主站、职能部门、全部学院的通知公告到一个索引；提供官网没有的检索能力：布尔、短语、字段、来源/类型、日期区间、正则、附件、JSON 输出。

边界：不抓需要登录的系统（一网通办、教务系统），不抓微信公众号正文。

## 2. 总体架构

```mermaid
flowchart LR
  sites[学校/部门/学院网站] -->|nwq crawl| idx[(index.sqlite)]
  gha[GitHub Actions 每日] -->|nwq crawl + 发布| rel[Release 资产 index.sqlite.zst]
  rel -->|nwq sync| local[(本地 index.sqlite)]
  local -->|nwq search/show/open| user[用户]
```

| crate | 职责 | 计划依赖 |
|---|---|---|
| nwq-core | 领域模型 Source/SourceKind/Notice/Attachment；查询语言（手写递归下降解析为 AST）；部分日期解析；无 IO | serde, chrono, thiserror |
| nwq-store | SQLite schema 与迁移（`PRAGMA user_version`）、upsert、AST→SQL、排序分页、`regexp` 函数 | rusqlite (bundled, functions), regex, thiserror |
| nwq-crawl | 来源目录 `sources.toml`（`include_str!` 内嵌）、HTTP、列表/详情解析、增量与限速 | tokio, reqwest (rustls), scraper, url, toml, thiserror |
| nwq | clap CLI、表格/JSON 输出、sync 下载校验、打开浏览器 | clap, anyhow, directories, comfy-table, serde_json, open, zstd, sha2, reqwest, indicatif, tempfile |

依赖方向 `nwq → nwq-crawl → nwq-store → nwq-core`；库用 thiserror，仅二进制用 anyhow。

## 3. 数据来源

所有已调研站点使用同一套静态 CMS（2026-12-14 核实）：

- 列表 `<栏目>/index.htm`，更早页面 `index1.htm … indexN.htm`（index1 = 第 2 页；编号从最新往回数，新增条目后页面内容会偏移）。详情 `<栏目>/<32位hex>.htm`。
- 站内搜索 `POST /cms/web/search/index.jsp`，带 token。www.nwafu.edu.cn 无 `robots.txt`（404）。
- 学校通知公告 `https://www.nwafu.edu.cn/whwm/tzgg/index.htm`（149 页 × 20）：`ul > li > a.item[href]`，含 `.time`（`.day`=年，`.month`=`MM-DD`）、`.title`、`.summary`。许多条目指向站外（gs.nwsuaf.edu.cn、gs.nwafu.edu.cn、mp.weixin.qq.com、cg.nwafu.edu.cn）。
- 教务处 `https://jiaowu.nwsuaf.edu.cn/tzggB/index.htm`（116 页）、信息工程学院 `https://cie.nwafu.edu.cn/dtytz/tzgg/index.htm`（132）、农学院 `https://nxy.nwafu.edu.cn/xytz/tzgg_xwzx/index.htm`（305）：`<li><span>[YYYY-MM-DD]</span><a href="<uuid>.htm" title="…">…</a></li>`。
- 其他栏目：研究生院 `https://yjshy.nwsuaf.edu.cn/tzgg/index.htm`、就业 `https://job.nwsuaf.edu.cn/xwgg/tzgg/index.htm`、综合素质教育学院 `https://zhsz.nwafu.edu.cn/tzgg/index.htm`、人工智能与机器人学院 `https://air.nwafu.edu.cn/tzgg/index.htm`、生命科学学院 `https://life.nwafu.edu.cn/tzgg/`、后勤 `https://gs.nwsuaf.edu.cn/tzggB/`、水保学院 `https://iswc.cas.cn/xwdt/tzgg_171981/`（不同 CMS）。
- 置顶条目不论日期都在列表顶部（学校：2026-09-29 在 12-11 之上；cie：2023-04-20 置顶）。
- 详情页：`<div class="info">作者：…　　来源：…　　发布日期：YYYY-MM-DD …</div>`；正文在 `.article` 或 `.article2`；附件在「相关附件」列表或正文内联 `../docs/YYYY-MM/<uuid>.<ext>`。
- 学院目录 `https://www.nwafu.edu.cn/xxdw/xybs/index.htm`；域名混用 `nwafu.edu.cn` / `nwsuaf.edu.cn`；http 重定向到 https。

来源目录 `crates/nwq-crawl/sources.toml`：

```toml
[preset.span-date]          # jiaowu / cie / nxy 等
item = "li"                 # 列表条目
link = "a[href]"            # 标题取 title 属性，缺省取文本
date = "span"               # 文本中用正则 (\d{4})\D+(\d{1,2})\D+(\d{1,2}) 取日期
page = "index{n}.htm"       # 第 n+1 页文件名，n 从 1 起，替换 list URL 的最后一段
body = ".article, .article2, .art-body"   # 列表条目会跨站（学校列表 → gs 详情），两个 preset 的详情选择器相同
info = ".article_author, .info, .art-meta" # 作者/来源/发布日期
strip = "h2.t, .info, #fujian"            # 正文中剔除的元素，script/style 总是剔除

[preset.card]               # 学校主站
item = "li"
link = "a.item"
date = ".time"              # "2026 09-29" 同样匹配上述正则
title = ".title"            # 可选；缺省取 link 的 title 属性，再缺省取 link 文本
page = "index{n}.htm"
body = ".article, .article2, .art-body"
info = ".article_author, .info, .art-meta"
strip = "h2.t, .info, #fujian"

[[source]]
id = "school"               # 稳定 ID：小写 ASCII，用于 --src 和 src:
name = "学校通知公告"
kind = "school"             # school | department | college
list = "https://www.nwafu.edu.cn/whwm/tzgg/index.htm"
preset = "card"             # 可在 source 内覆盖任一 preset 字段
```

条目缺 link 或 date 则跳过。已核实的模板差异（2026-12-14）：

- 学校列表 `a.item` 的 `title=""` 为空，标题取 `.title`；school 详情标题在正文外（`h3#shareTitle`），元信息在 `.article_author`，正文 `div.article`；gs 详情用 `h1#article_title`、`.art-meta`、`#content.art-body`。
- jiaowu 详情的标题、`.info`、`#fujian` 都在正文容器内，故需 `strip`；cie 详情 `.info` 中 `作者：`/`来源：` 常为空 → `None`。
- 置顶条目只出现在第 1 页（cie 前 4 条）。列表中个别 `title` 属性含换行，空白一律折叠。
- 不存在的列表页：302 → `/403.htm` → 最终 404。
- 学校列表**并非全程按日期倒序**：index–index2 是最新 ~50 条（2026 年），之后从 2009 年起按日期**升序**排到 index148（2025-12）。2022–2025 年的条目位于 index137 之后。故 source 可设 `tail = true`（school 已设）：头部按下述规则抓完后，从 pager 中最大的页号（index148）起**倒序**往前抓，直到某页全部早于 `since`（或全部已在库中）为止；`--max-pages` 对头部与尾部合计。实测默认窗口内 school 共 277 条（2022-12-15 起），再次运行只请求 2 个列表页。
- 部分学院页（如 `cie.nwafu.edu.cn/dqgz/...`）与站外链接（`rcb.nwafu.edu.cn/zt/`、`lib.nwafu.edu.cn/engine2/`）使用其他模板，M1 实测约 7% 的条目因此 `body = NULL`（抓取时打印“未找到正文”）。
附件规则固定：详情页内 `a[href]` 的 href、或 `iframe` 的 `data-src`/`src`，含 `/docs/` 或以 `pdf doc docx xls xlsx ppt pptx zip rar 7z wps` 结尾的链接，去重，名称取 `download` 属性或链接文本（iframe 取文件名）。

通用解析规则：

- 日期：先匹配 `YYYY M D`；失败时回退到整段文本的日在前格式 `DD YYYY-MM`（gs / xuegong 的日期卡片 `11` / `2026-12`）。
- 条目本身即链接（`link` 匹配 `item` 自身，如 xuegong 的 `#list-content > a`）时，直接使用该元素。
- 标题取自链接文本时，剔除其首/尾的列表日期（dyxy 的 `<a><span>日期</span>标题</a>`）。
- 详情元信息标签识别 `作者 来源 发布日期 发布时间 时间 浏览次数 点击次数 字号`（iswc 用 `时间：`）。

目录（37 个来源，`sources.toml` 顺序）：

- school：学校通知公告。
- department（学校职能部门，面向学生的）：教务处 jiaowu、研究生院 yjshy、后勤管理服务处 gs、就业指导中心 job、学生工作部（学生处）xuegong、校团委 54youth、国际合作与交流处 gjc、本科招生网 zhshw。
- college（学院及教学单位）：农学院 nxy、植物保护学院 ppc、园艺学院 yyxy、动物科技学院 dkxy、草业与草原学院 cga、动物医学院 dyxy、林学院 cf、风景园林艺术学院 ylxy、资源环境学院 zhxy、水土保持科学与工程学院 iswc（`iswc.cas.cn`，`page = "index_{n}.html"`）、水利与建筑工程学院 sjxy、机械与电子工程学院 cmee、信息工程学院 cie、人工智能与机器人学院 air、食品科学与工程学院 food、葡萄酒学院 wine、生命科学学院 life、理学院 lxy、化学与药学院 hxyyxy、经济管理学院 cem、人文社会发展学院 ch、马克思主义学院 iipe、语言文化学院 fld、国际学院 is、梅西学院 mc、体育部 tyb、继续教育学院 cjxy、综合素质教育学院 zhsz。

除 span-date、card 外新增两个预设：`sort`（`.sort_rightcont` 模板：列表 `li > span.date`，详情 `h1` + `h2` 元信息 + `.cont`，`.Annex` 附件在正文外）与 `tw`（Tailwind 模板：`#list-content > div` 内 `h3 a` + `span`，详情 `#article_title` / `#article_meta` / `#content` / `#attachment`）；其余站点在预设上用 source 字段覆盖选择器。

不收录图书馆：`lib.nwafu.edu.cn` 是 JS 渲染的门户，没有静态列表页可抓。正文只有 PDF iframe、图片或附件的通知（cf、lxy、is、xuegong 等）`body = NULL`，附件仍入库。

## 4. 增量抓取

- 从 `index.htm` 起逐页；某页全部条目 URL 已在库中 → 停（置顶条目不影响该判定）；`--full` 忽略此规则。
- 时间窗口：只收录发布日期 ≥ `since`（默认今天往前 4 年），某页全部条目早于 `since` → 停；第 2 页起列表页返回 4xx → 停；第 1 页失败或解析出 0 条 → 该来源报错。
- URL 规范化作为去重键：scheme→https、host 小写、`.nwsuaf.edu.cn`→`.nwafu.edu.cn`、去 fragment（2026-12-14 核实 www/jiaowu/cie/gs 两域名页面一致）。同一通知出现在多个来源 → 一条 notice，多条 notice_sources。
- 只对 host 属于 `*.nwafu.edu.cn` / `*.nwsuaf.edu.cn` 或任一来源 list host 的条目抓详情；其他（微信等）只存列表信息，`body = NULL`。列表条目本身指向文件（`/docs/` 或文件扩展名）时不抓取，直接存为附件（名称取列表标题），`body = NULL`。详情按 host 匹配来源规则解析（该 host 上第一个来源的规则），无匹配则用所属来源的规则（学院转载教务处、研究生院通知时模板不同）。
- 礼貌：UA `nwq/<version> (+https://github.com/bfmhno3/nwafu-query)`；每 host 串行、请求间隔 ≥500 ms；最多 8 个 host 并行；超时 20 s；仅超时/5xx 重试 3 次（1/2/4 s）；详情 4xx → 仅保存列表信息并计入“失败”；详情超时/5xx/网络错误 → 不入库、计入“失败”，仅当之后某次运行再次抓到该页（或 `--full`）才会重试；增量运行对库中已有条目只建立与来源的关联，不更新内容。
- 单来源失败不影响其他来源；结束时按来源打印 新增/更新/失败；首页解析出 0 条视为模板失效。
- 退出码：0 全部成功，2 部分来源失败（CI 仍发布索引后再标红），1 致命错误。

## 5. 数据模型

`PRAGMA user_version = 1`（`SCHEMA_VERSION` 常量在 nwq-store）：

```sql
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);  -- built_at, nwq_version, since
CREATE TABLE sources (id TEXT PRIMARY KEY, name TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('school','department','college')), list_url TEXT NOT NULL);
CREATE TABLE notices (id INTEGER PRIMARY KEY, url TEXT NOT NULL UNIQUE, title TEXT NOT NULL,
  published TEXT NOT NULL,  -- YYYY-MM-DD
  author TEXT, origin TEXT, body TEXT, fetched_at TEXT NOT NULL);
CREATE INDEX notices_published ON notices(published DESC);
CREATE TABLE notice_sources (notice_id INTEGER NOT NULL REFERENCES notices(id) ON DELETE CASCADE,
  source_id TEXT NOT NULL REFERENCES sources(id), PRIMARY KEY (notice_id, source_id));
CREATE TABLE attachments (notice_id INTEGER NOT NULL REFERENCES notices(id) ON DELETE CASCADE,
  name TEXT NOT NULL, url TEXT NOT NULL, ext TEXT, PRIMARY KEY (notice_id, url));
CREATE VIRTUAL TABLE notice_fts USING fts5(title, body, files, tokenize = 'trigram case_sensitive 0');
```

`notice_fts.rowid = notices.id`，由 nwq-store 在同一事务里维护（`files` = 附件名以换行拼接）。body 为纯文本（去标签、合并空白）。body 每个块级元素占一行。体积（2026-12-14 抽样：三个来源各 `--max-pages 10`，`VACUUM` 后）：449 条通知（含正文 426、附件 630），raw 6,189,056 B，`zstd -19` 1,963,258 B；每条 ≈ 13.8 KB raw / 4.4 KB zstd。四年窗口外推：cie 216 + jiaowu 873 + school 277（`tail` 全窗口实测）≈ 1,370 条 → 约 18.8 MB raw / 6.0 MB zstd；目录全部 37 个来源（按三源均值 ≈ 457 条/源）≈ 16,900 条 → 约 233 MB raw / 74 MB zstd，低于 100 MB 上限，默认窗口保持 4 年。若压缩后 >100 MB，缩短默认时间窗口。

## 6. 检索语言

```
query   = or ;
or      = and { ("OR" | "|") and } ;
and     = unary { unary } ;              (* 空白分隔即 AND *)
unary   = [ "-" ] primary ;
primary = "(" or ")" | field ":" value | value ;
value   = '"' 任意非引号字符 '"' | "/" 正则（\/ 转义）"/" | word ;
word    = 连续的非空白且非 ( ) " | 字符 ;
```

| 字段 | 别名 | 含义 | 例 |
|---|---|---|---|
| （无） | | 标题+正文+附件名，子串 | `奖学金` |
| `title:` | `t:` | 标题 | `t:筑梦` |
| `body:` | `b:` | 正文 | `body:"线上提交"` |
| `file:` | `f:` | 附件名 | `file:申请表` |
| `ext:` | | 附件扩展名 | `ext:xlsx` |
| `src:` | | 来源 id 或名称子串 | `src:cie`、`src:教务` |
| `kind:` | | school/department/college 或 学校/部门/学院 | `kind:college` |
| `after:` `before:` | | 含边界日期：YYYY / YYYY-MM / YYYY-MM-DD（`after:2026-09` = ≥09-01，`before:2026-09` = ≤09-30） | `after:2026-09` |
| `has:` | | `attachment` | `has:attachment` |

语义：ASCII 不区分大小写；子串匹配；`/re/` 为 Rust regex，默认不区分大小写（`(?-i)` 关闭），默认作用于标题+正文（不含附件名），`file:/re/` 作用于附件名。

细则：

- `OR` 仅大写（或 `|`）；小写 `or` 是普通词。
- 未知的 `name:` 不是字段，整个 token 作为普通词（如 `http://x`）。
- 字段分隔符仅 ASCII `:`，全角 `：` 不算。
- `-` 必须紧贴检索项；`-` 后为空白、`)`、`|` 或结尾是错误。
- `ext:`/`src:`/`kind:`/`after:`/`before:`/`has:` 不接受正则；`has:` 只接受 `attachment`。
- `src:v` = 来源 id 等于 v（ASCII 小写化）或名称包含 v。
- 引号短语无转义；正则内 `\/` 表示 `/`，其他 `\x` 原样交给 regex。

编译：≥3 字符的文本叶子 → `id IN (SELECT rowid FROM notice_fts WHERE notice_fts MATCH ?)`（列过滤 + 双引号转义，参数绑定）；<3 字符 → 对应列 `LIKE ? ESCAPE '\'`（正文用 `ifnull(body,'')`，使取反对无正文的通知仍正确）；正则 → 自定义 `regexp(pattern, text)` 函数（编译结果缓存，无效正则在编译查询时即报错）。

排序：默认 `published DESC, id DESC`；`--sort relevance` 对所有「正向且 ≥3 字」的文本叶子以 OR 连接做 FTS 查询，经 LEFT JOIN 取 `bm25(notice_fts)`，未命中的行（如仅 LIKE 命中）排在最后；无此类叶子时回退日期排序并在 stderr 提示。

## 7. CLI

| 命令 | 参数 | 行为 |
|---|---|---|
| `nwq search` / `s` | `<QUERY>...`（拼接为查询串）, `--src <ID>`(可重复), `--kind <KIND>`(可重复), `--since/--until <DATE>`, `-n/--limit <N>`=20（0 不限）, `--sort date\|relevance`, `--format table\|json\|jsonl\|url` | 选项可写在查询词之间或之后（argv 预处理会把已识别的选项前移；单独的 `-n` 总是选项）。表格列：ID、日期、来源（名称）、标题（按显示宽度截断）、附件数；旗标等价于 AND 对应字段项，重复的 `--src`/`--kind` 之间为 OR。无结果、结果被截断、相关度排序回退的提示写 stderr，无结果仍退出 0。json/jsonl 字段：`id,title,published,url,author,origin,sources[{id,name}],attachments[{name,url,ext}]`，不含 `body` |
| `nwq show <ID>` | | 标题（加粗）、日期、来源、作者、发布单位、链接、空行、正文（无正文时提示用 `nwq open`）、附件列表；终端控制字符会被过滤 |
| `nwq open <ID>` | | 系统浏览器打开 URL；仅 http(s)，否则拒绝 |
| `nwq sources` | `--kind`(可重复) | 列 ID、名称、类型、通知数、最近发布 |
| `nwq sync` | `--url <URL>`（env `NWQ_INDEX_URL`）, `--force` | 读 manifest（`sha256`/`size` 描述**解压后**的 `index.sqlite`）→ schema 不符则提示升级 nwq；本地文件 size 与 sha256 均相同则“已是最新”（`--force` 跳过此检查）；否则下载 `.zst` 到临时文件，流式解压并计算 sha256（超过 `size` 即中止），校验通过后原子替换；下载进度条输出到 stderr（非终端时不显示） |
| `nwq crawl` | `--src <ID>`(可重复), `--full`, `--since <DATE>`, `--max-pages <N>` | 见第 4 节；每个来源一行 `<id>\t新增 N\t更新 N\t失败 N`（出错时附 `\t错误：…`），进度与警告写 stderr |
| `nwq status` | | 索引路径与大小、schema、构建时间、nwq 版本、收录起始、来源数、通知数（含正文）、附件数 |

全局 `--db <PATH>`（env `NWQ_DB`），默认 `directories::ProjectDirs::from("", "", "nwq")` 的 data 目录下 `index.sqlite`；`--color auto|always|never`：auto = stdout 为终端且未设置非空的 `NO_COLOR`；颜色仅用于加粗表头与 `show` 的标签。

示例：

```sh
nwq s 奖学金 -研究生 after:2026-09
nwq s 't:推免 OR t:保研' --kind college
nwq s ext:xlsx 名单 --src cie --format json
nwq s '/第[一二三]轮/' src:jiaowu
```

## 8. 索引发布

`.github/workflows/index.yml`：cron `0 22 * * *`（北京 06:00）+ `workflow_dispatch`；构建 nwq → 下载上一版 `index.sqlite.zst`（首跑无 release 则从头抓取）→ `nwq crawl --db index.sqlite` → `VACUUM` → `manifest.json {schema_version, built_at, sha256, size}` → `zstd -19` → `gh release upload index … --clobber`。默认 URL `https://github.com/bfmhno3/nwafu-query/releases/download/index/`。

- manifest 的 `sha256`/`size` 描述**解压后**的 `index.sqlite`，在 `VACUUM` 之后计算。
- 固定 prerelease tag `index`，首次运行时自动创建。
- 先上传 `index.sqlite.zst` 再上传 `manifest.json`：两次上传之间客户端会校验失败而不会替换本地索引。
- crawl 退出码 1 → 作业失败、不发布；退出码 2（部分来源失败）→ 照常发布，随后将本次运行标红。

风险：GitHub 托管 runner 访问校园站点或学生访问 GitHub 可能慢/受限（unverified）。退路：自建 runner/VPS cron；`NWQ_INDEX_URL` 指向国内镜像。

### 二进制发布

`.github/workflows/release.yml`：推送 tag `v*.*.*`（`just release` + `git push --follow-tags`）触发；在原生 runner 上构建 6 个目标（Linux gnu/musl × Windows，各 x86_64 与 aarch64），逐个运行冒烟测试（`--version`、`sync`、`status`、`search`），全部成功后才创建 GitHub Release：资产 `nwq-<target>.tar.gz|zip` + `SHA256SUMS`，正文为 cog 生成的 changelog，并标记 `--latest`（`index` prerelease 不参与）。`workflow_dispatch` 为演练：只构建和冒烟测试，不发布。前置条件：`index` release 已存在，因为冒烟测试会运行 `sync`。

## 9. 工程约定

workspace 结构、just 配方、cocogitto 发版流程、Nix 环境见 [AGENTS.md](../AGENTS.md)，此处不重复。

## 10. 路线图

- **M0** 骨架（已完成）。
- **M1**（已完成）crawl + store：school、jiaowu、cie 端到端入库，`crawl`/`status`，fixture 测试，实测索引体积。
- **M2**（已完成）查询语言 + `search/show/open/sources`。
- **M3** 全量来源目录、`index.yml`、`sync`。（已完成）
- **M4**（已完成）tag 触发多平台二进制发布（Linux gnu/musl、Windows，x86_64/aarch64；不含 macOS）+ 安装说明（含 Nix flake）。
- 之后可选 TUI/Web 前端（复用 nwq-store）。
