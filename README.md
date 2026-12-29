# md-ol-pad

将 Markdown 与 MDX 中连续有序列表的数字标记按最大编号位数自动对齐前导零（例如 10 项以上将 `1.` 对齐为 `01.`，100 项以上对齐为 `001.`），并在列表缩减时自动去掉多余前导零。

## 特性

- **零侵入局部编辑**：仅修改数字标记与受影响的续行/嵌套缩进，不重排正文，保留原有编号数值、`.` / `)` 分隔符、CRLF 行尾与 UTF-8 BOM。
- **CommonMark + 扩展边界安全**：跳过 Frontmatter（YAML `---` / TOML `+++`）、围栏与缩进代码块、数学块（`$$`）与 HTML 注释；支持嵌套列表、引用块（`>`）、GFM 脚注、`:::` 容器指令及 MDX（优先原生 MDX 解析，遇到非标准写法自动降级到等长字节掩码）。
- **轻量快速**：仅依赖 `markdown`（`markdown-rs`）与 `lexopt`，无重型正则或过程宏依赖，适合作为 `prek` 远程 `language: rust` Hook 冷编译或单二进制分发。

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

- `md-ol-pad`：运行 `md-ol-pad --fail-on-change`，自动对齐并在发生改写时阻断提交。
- `md-ol-pad-check`：运行 `md-ol-pad --check`，仅做只读校验。

### 方式 2：预编译单二进制 + `language = "system"`

推送 `YYYY.MM.DD` 日期 tag（同日多次发版可用 `YYYY.MM.DD.1`，例如 `2026.12.29`）后，GitHub Release 会自动提供 `x86_64-pc-windows-msvc`（`.zip`）、`x86_64-unknown-linux-musl`（`.tar.gz`）、`SHA256SUMS.txt` 与 Scoop manifest（`md-ol-pad.json`）。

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
entry = "md-ol-pad --fail-on-change"
language = "system"
files = "\\.mdx?$"
```

## 与 `rumdl` 协作

`md-ol-pad` 不改写数字本身的递增值，与 `rumdl` 的 `MD029`（`style = "ordered"`）和 `MD030` 职责正交。建议在格式化流水线中先执行 `rumdl fmt`，再执行 `md-ol-pad`。

## CLI 用法

```text
md-ol-pad [OPTIONS] [PATHS...]
```

| 选项 | 说明 |
| :--- | :--- |
| `--check` | 只读检查，存在未对齐文件时退出 `1` |
| `--fail-on-change` | 就地改写，只要修改了任意文件即退出 `1` |
| `--stdin` | 从标准输入读取并输出至标准输出（适配编辑器格式化） |
| `--stdin-filename <PATH>` | 配合 `--stdin` 根据 `.mdx` 扩展名自动启用 MDX 模式 |
| `--mdx` | 强制启用 MDX 解析 |
| `--exclude <GLOB>` | 排除匹配的相对路径（可重复指定） |
| `--no-ignore` | 目录扫描时不遵循 `.gitignore` 与默认忽略目录（仅跳过 `.git`） |
| `-h`, `--help` | 打印帮助信息 |
| `-V`, `--version` | 打印版本号 |

**退出码**：`0` 成功；`1` 格式未对齐（`--check`）或自动改写触发阻断（`--fail-on-change`）；`2` 参数错误或 I/O 失败。
