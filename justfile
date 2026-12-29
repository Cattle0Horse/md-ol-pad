[windows]
set shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

# 列出所有可用任务
default:
    @just --list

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
    tombi format {{ args }}

# 检查 TOML 文件格式
[group('format')]
format-toml-check *args:
    tombi format --check {{ args }}

# 格式化 justfile
[group('format')]
format-justfile:
    just --fmt --unstable

# 检查 justfile 格式
[group('format')]
format-justfile-check:
    just --fmt --check --unstable

# 使用 rumdl 格式化 Markdown 文件
[group('format')]
format-md *args=".":
    rumdl fmt --deny-config-warnings {{ args }}

# 检查 Markdown 文件格式
[group('format')]
format-md-check *args=".":
    rumdl fmt --check --deny-config-warnings {{ args }}

# 全仓静态 Lint
[group('check')]
lint: lint-rust lint-toml lint-md

# 运行 clippy（所有告警视为错误）
[group('check')]
lint-rust:
    cargo clippy --all-targets -- -D warnings

# 检查 TOML 语法与 schema
[group('check')]
lint-toml *args:
    tombi lint --error-on-warnings {{ args }}

# 检查 Markdown 规范
[group('check')]
lint-md *args=".":
    rumdl check --deny-config-warnings {{ args }}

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

# 注册本地 prek Git hooks
[group('dev')]
install-hooks:
    prek install
