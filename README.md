# md-ol-pad

将 Markdown 与 MDX 中连续有序列表的数字标记按最大编号位数自动对齐前导零（例如 10 项以上将 `1.` 对齐为 `01.`，100 项以上对齐为 `001.`），并在列表缩减时自动去掉多余前导零。

## 特性

- **零侵入局部编辑与结构守卫**：仅修改数字标记与受影响的续行/嵌套缩进，不重排正文，保留原有编号数值、`.` / `)` 分隔符、CRLF/CR 行尾与 UTF-8 BOM；改写后自动校验解析结构等价性，防止极端缩进或 Tab 边界改变渲染结果，并采用同目录临时文件原子写盘。
- **CommonMark + 扩展边界安全**：跳过 Frontmatter（YAML `---` / TOML `+++`）、围栏与缩进代码块、数学块（`$$`）与 HTML 注释；支持嵌套列表、引用块（`>`）、GFM 脚注、`:::` 容器指令及原生 MDX（遇到非法或异常 MDX 语法时安全跳过不改写）。
- **轻量快速**：标准 Markdown 采用 `pulldown-cmark`（关闭默认特性）配合字节级快速预筛与单遍补丁，MDX 采用带解析预算的 `markdown-rs`，连同 `lexopt` 与 `ignore` 全程无过程宏依赖，适合作为单二进制分发或 `prek` 远程 `language: rust` Hook 使用。

## 接入方式

### 方式 1：`prek` / `pre-commit` 远程 Hook（自动编译并跨仓共享缓存）

在目标仓库的 `prek.toml` 中添加：

```toml
[[repos]]
repo = "https://github.com/Cattle0Horse/md-ol-pad"
rev = "2026.12.29"
hooks = [{ id = "md-ol-pad" }]
```

`.pre-commit-hooks.yaml` 同时提供两个 Hook：

- `md-ol-pad`：运行 `md-ol-pad format`，就地对齐并在文件发生改写时由 `prek` / `pre-commit` 自动阻断提交。
- `md-ol-pad-check`：运行 `md-ol-pad check`，仅做只读校验。

### 方式 2：预编译单二进制 + `language = "system"`

手动触发 `just release`（或 `gh workflow run release.yml`，会在构建通过后自动按 UTC 日期创建 `YYYY.MM.DD` 或同日递增 `YYYY.MM.DD.N` tag）或手动推送日期 tag 后，GitHub Release 会自动提供 `x86_64-pc-windows-msvc`（`.zip`）、`x86_64-unknown-linux-musl`（`.tar.gz`）、`SHA256SUMS.txt` 与 Scoop manifest（`md-ol-pad.json`）。

Windows 通过 Scoop 安装：

```powershell
scoop install https://github.com/Cattle0Horse/md-ol-pad/releases/latest/download/md-ol-pad.json
```

安装至 `PATH` 后，可在任意仓库的 `prek.toml` 中直接调用：

```toml
[[repos]]
repo = "local"

[[repos.hooks]]
id = "md-ol-pad"
name = "Align ordered list markers with leading zeros"
entry = "md-ol-pad format"
language = "system"
files = "\\.mdx?$"
```

## 与 `rumdl` 协作

`md-ol-pad` 不改写数字本身的递增值，与 `rumdl` 的 `MD029`（`style = "ordered"`）和 `MD030` 职责正交。建议在格式化流水线中先执行 `rumdl fmt`，再执行 `md-ol-pad format`。

## CLI 用法

```text
md-ol-pad <COMMAND> [OPTIONS] [PATHS...]
```

| 子命令 | 说明 |
| :--- | :--- |
| `check` | 只读检查，存在未对齐文件时退出 `1` |
| `format` | 就地改写并对齐有序列表前导零 |

| 选项 | 说明 |
| :--- | :--- |
| `--exclude <GLOB>` | 排除匹配的相对路径（可重复指定，适用于 `check` / `format`） |
| `-h`, `--help` | 打印帮助信息（支持子命令级 `--help`） |
| `-V`, `--version` | 打印版本号 |

**退出码**：`0` 成功（`check` 通过或 `format` 完成）；`1` `check` 发现未对齐文件；`2` 参数错误或 I/O 失败。
