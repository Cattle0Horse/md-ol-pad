# 仓库指南

`md-ol-pad` 是面向多仓库复用的单职责 Rust CLI 与 `prek`/`pre-commit` Hook 工具，用于将 Markdown / MDX 中连续有序列表的数字标记按最大宽度动态补齐（或修剪）前导零，并同步调整续行与嵌套子列表缩进。

## 模块边界

- `src/lib.rs`：对外稳定库接口（`FormatOptions`、`FormatResult`、`format_ordered_lists`）。
- `src/mask.rs`：UTF-8 BOM 剥离、Frontmatter 范围探测、`:::` 容器指令围栏行等长字节掩码、MDX 平衡检查回调与降级掩码。
- `src/format.rs`：`markdown-rs` AST 解析（MDX 原生优先 + 失败降级掩码）、有序列表与缩进增量收集、倒序字节补丁应用。
- `src/files.rs`：目标收集（Git 仓走 `git ls-files -z` 复用 `.gitignore`，非 Git 仓回退 `std::fs`）、线性 DP glob 匹配与批量文件处理。
- `src/cli.rs`：`lexopt` 参数解析与可注入 I/O 的进程内执行入口；`src/main.rs` 仅做薄转发。

## 关键不变量

- **严格控制依赖规模**：本仓同时支持 `prek` `language: rust` 远程冷编译，禁止引入 `clap`、`ignore`/`regex-automata`、`serde` 等重型传递依赖，保持极简依赖树（`markdown` + `lexopt`）。
- **字节偏移等长与局部补丁**：所有预处理掩码必须按 UTF-8 字节逐一替换非换行符为 ASCII 空格，确保 AST `Position.offset` 与原文档字节偏移 100% 对齐；绝不重排无关正文，保留原有数值、`.` / `)` 分隔符、CRLF 与 UTF-8 BOM。
- **幂等与双向可逆**：连续执行两轮结果必须零变化；列表缩减回 10 项以下时必须同步移除多余前导零与对应的续行缩进空格。
- **退出码契约**：`0` 表示通过或 write 模式完成，`1` 表示 `--check` 发现未对齐或 `--fail-on-change` 改写了文件，`2` 表示参数或 I/O 错误。
- **日期版本发布**：对外 Git tag 采用日历版本（CalVer）`YYYY.MM.DD`（同日修订加 `.N`，如 `2026.12.29.1`），不在 tag 中加 `v` 前缀；因 Cargo 强制要求无前导零 SemVer，`Cargo.toml` 保留合规 SemVer，Release 构建通过 `MD_OL_PAD_VERSION` 环境变量将日期 tag 注入 `--version`。
- **工作流安全与版本锁定**：`.github/workflows/` 中所有第三方 `uses:` 必须锁定完整 40 位 Commit SHA 并保留版本注释，显式固定工具版本（Rust toolchain、`prek-version`），顶层声明 `permissions: {}`、按 job 授予最小权限，`actions/checkout` 设置 `persist-credentials: false`，且不将上下文表达式直接插值进 `run:`。

## 验证入口

开发辅助工具链由 `mise.toml` + `mise.lock` 锁定（首次运行 `just install` 安装并注册本地 Git hooks）。运行 `just --list` 查看任务；改动后执行 `just check`（格式化检查、clippy、TOML/Markdown 与 GitHub Actions `pinact`/`actionlint`/`zizmor` 审计及全量测试）。
