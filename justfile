[windows]
set shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

# 列出所有可用任务
default:
    @just --list

# 初始化锁定工具链并注册本地 Git hooks
[group('setup')]
setup:
    mise install --locked
    mise exec -- prek install

# 按 prek.toml 安装本地 Git hooks
[group('setup')]
hooks-install:
    mise exec -- prek install

# 手动运行 prek Git hooks
[group('setup')]
hooks-run *args:
    mise exec -- prek run {{ args }}

# 将 GitHub Actions 引用锁定或升级为完整 Commit SHA
[group('maintain')]
pin-workflows *args:
    mise exec -- pinact run {{ args }}

# 格式化全仓代码、配置与文档
[group('format')]
format: format-rust format-toml format-justfile format-md

# 检查全仓代码、配置与文档格式
[group('format')]
format-check: format-rust-check format-toml-check format-justfile-check format-md-check

# 格式化 Rust 代码
[group('format')]
format-rust:
    cargo fmt

# 检查 Rust 代码格式
[group('format')]
format-rust-check:
    cargo fmt --check

# 格式化 TOML 文件
[group('format')]
format-toml *args:
    mise exec -- tombi format {{ args }}

# 检查 TOML 格式
[group('format')]
format-toml-check *args:
    mise exec -- tombi format --check {{ args }}

# 格式化 justfile
[group('format')]
format-justfile:
    mise exec -- just --fmt --unstable

# 检查 justfile 格式
[group('format')]
format-justfile-check:
    mise exec -- just --fmt --check --unstable

# 格式化 Markdown 文件
[group('format')]
format-md *args=".":
    mise exec -- rumdl fmt --deny-config-warnings {{ args }}

# 检查 Markdown 格式
[group('format')]
format-md-check *args=".":
    mise exec -- rumdl fmt --check --deny-config-warnings {{ args }}

# 全仓静态 Lint
[group('check')]
lint: lint-rust lint-toml lint-md lint-workflows

# 检查 Rust 代码 Lint
[group('check')]
lint-rust:
    cargo clippy --all-targets -- -D warnings

# 检查 TOML 语法与 Schema
[group('check')]
lint-toml *args:
    mise exec -- tombi lint --error-on-warnings {{ args }}

# 检查 Markdown 规范与相对链接
[group('check')]
lint-md *args=".":
    mise exec -- rumdl check --deny-config-warnings {{ args }}

# 检查 GitHub Actions 语法、安全与完整 Commit SHA 锁定
[group('check')]
lint-workflows *args:
    mise exec -- pinact run --fix=false --no-api {{ args }}
    mise exec -- actionlint {{ args }}
    mise exec -- zizmor --no-progress {{ if args == "" { ".github/workflows" } else { args } }}

# 运行全套静态检查
[group('check')]
check: format-check lint

# 运行单元测试与集成测试
[group('test')]
test *args:
    cargo test --locked {{ args }}

# 构建 Release 二进制
[group('dev')]
build:
    cargo build --release --locked

# 触发远程 Release 工作流自动计算日期 tag 并发布（支持透传 gh 参数，如 -f dry_run=true）
[group('maintain')]
release *args:
    gh workflow run release.yml {{ args }}
