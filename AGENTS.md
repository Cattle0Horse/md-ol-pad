# 仓库指南

`md-ol-pad` 是面向多仓库复用的单职责 Rust CLI 与 `prek`/`pre-commit` Hook 工具，用于将 Markdown / MDX 中连续有序列表的数字标记按最大宽度动态对齐前导零，并可逆补偿续行与嵌套缩进

## 架构边界与不变量

- **单向分层与公开面**：`src/lib.rs` 对外仅承诺 `FormatOptions`、`FormatResult` 与 `format_ordered_lists`（仅 `cli` 为带 `#[doc(hidden)]` 的内部入口）；依赖方向严格单向无环（`main.rs` → `cli` → `files` → `format` → `mask`），格式化与掩码核心保持纯内存无 I/O，文件系统遍历、`.gitignore`、`--exclude` 过滤、并发批处理与原子写盘收敛在 `src/files/`
- **精简依赖树**：避免引入 `clap`、`serde` 等过程宏重型依赖，仅维持 `pulldown-cmark`（标准 `.md` 事件流解析，关闭默认特性）、`markdown`（`.mdx` 解析，配 `catch_unwind`、迭代遍历/释放与解析预算）、`lexopt` 与 `ignore`（提供原生 `.gitignore` 遍历与 glob 排除）
- **字节等长掩码、单遍补丁与结构校验门禁**：预处理掩码按 UTF-8 字节 1:1 替换非换行符为 ASCII 字节，确保解析偏移与原文 100% 对齐；仅替换数字标记与受影响缩进，以单遍前向拼装应用补丁，并通过改写前后结构等价性校验（按列表二分隔离不安全编辑）保障渲染不变性，保留原有数值、`.` / `)` 分隔符、CRLF 与 UTF-8 BOM
- **幂等与双向可逆**：连续执行两轮结果零变化；列表缩减回 10 项以下时同步移除多余前导零与对应的续行缩进空格
- **退出码契约**：`0` 表示 `check` 通过或 `format` 完成，`1` 表示 `check` 发现未对齐，`2` 表示参数或 I/O 错误
- **日期版本发布**：对外 Git tag 采用 `YYYY.MM.DD`（同日修订追加 `.N`），不加 `v` 前缀；因 Cargo 强制无前导零 SemVer，`Cargo.toml` 保留合规 SemVer，Release 构建通过 `MD_OL_PAD_VERSION` 将日期 tag 注入 `--version`；自动算号与打 tag 统一在 `.github/workflows/release.yml` 的 `workflow_dispatch` 完成（配 `dry_run` 与串行 `concurrency`，构建通过后由 `gh release create --target` 原子创建 tag 与 Release），本地通过 `just release` 触发，不在本地维护双平台打 tag 脚本
- **工作流与工具链锁定**：开发辅助工具统一由 `mise.toml` + `mise.lock` 锁定；`.github/workflows/` 第三方 `uses:` 锁为完整 40 位 Commit SHA 并显式固定工具版本（Rust toolchain、mise），顶层 `permissions: {}`、按 job 授最小权限、`persist-credentials: false` 且不向 `run:` 直接插值上下文（由 `pinact`/`actionlint`/`zizmor` 兜底）

## 常用入口

- 常用顶层命令：`just check`、`just format`、`just test`、`just setup`
- 完整清单可执行：`just --list --group <setup|maintain|format|check|test|dev>`、`just --list` 查看
