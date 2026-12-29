[windows]
set shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

# 列出所有可用任务
default:
    @just --list

# 安装锁定开发工具链并注册本地 prek Git hooks
[group('setup')]
install:
    mise install --locked
    mise exec -- prek install -t pre-commit -t pre-push

# 将 GitHub Actions 引用锁定或升级为完整 Commit SHA
[group('dev')]
pin-workflows *args:
    mise exec -- pinact run {{ args }}

# 格式化全仓受管文件
[group('format')]
format: format-rust format-toml format-justfile format-md

# 检查全仓受管文件格式
[group('format')]
format-check: format-rust-check format-toml-check format-justfile-check format-md-check

# 使用 rustfmt 格式化 Rust 代码
[group('format')]
format-rust:
    cargo fmt

# 检查 Rust 代码格式
[group('format')]
format-rust-check:
    cargo fmt --check

# 使用 tombi 格式化 TOML 文件
[group('format')]
format-toml *args:
    mise exec -- tombi format {{ args }}

# 检查 TOML 文件格式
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

# 使用 rumdl 格式化 Markdown 文件
[group('format')]
format-md *args=".":
    mise exec -- rumdl fmt --deny-config-warnings {{ args }}

# 检查 Markdown 文件格式
[group('format')]
format-md-check *args=".":
    mise exec -- rumdl fmt --check --deny-config-warnings {{ args }}

# 全仓静态 Lint（Rust、TOML、Markdown、GitHub Actions）
[group('check')]
lint: lint-rust lint-toml lint-md lint-workflows

# 运行 clippy（所有告警视为错误）
[group('check')]
lint-rust:
    cargo clippy --all-targets -- -D warnings

# 检查 TOML 语法与 schema
[group('check')]
lint-toml *args:
    mise exec -- tombi lint --error-on-warnings {{ args }}

# 检查 Markdown 规范
[group('check')]
lint-md *args=".":
    mise exec -- rumdl check --deny-config-warnings {{ args }}

# 检查 GitHub Actions 语法、安全与完整 Commit SHA 锁定
[group('check')]
lint-workflows:
    mise exec -- pinact run --fix=false --no-api
    mise exec -- actionlint
    mise exec -- zizmor --no-progress .github/workflows

# 全仓静态检查与测试
[group('check')]
check: format-check lint test

# 运行全部单元测试与集成测试
[group('test')]
test *args:
    cargo test --locked {{ args }}

# 构建 Release 二进制
[group('build')]
build:
    cargo build --release --locked
