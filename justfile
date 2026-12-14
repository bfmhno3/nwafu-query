set shell := ["bash", "-euo", "pipefail", "-c"]

# List recipes
default:
    @just --list

# Format all code
fmt:
    cargo fmt --all

# Verify formatting
fmt-check:
    cargo fmt --all -- --check

# Clippy with warnings as errors
lint:
    cargo clippy --workspace --all-targets --locked -- -D warnings

# Run all tests
test:
    cargo test --workspace --locked

# Everything CI runs
check: fmt-check lint test

# Build the release binary
build:
    cargo build --release --locked -p nwq

# Run nwq, e.g. `just run search 奖学金`
[positional-arguments]
run *args:
    cargo run --quiet --locked -p nwq -- "$@"

# Install nwq into ~/.cargo/bin
install:
    cargo install --locked --path crates/nwq

# Install git hooks (commit-msg check)
setup:
    cog install-hook --all

# Check all commits against Conventional Commits
commits:
    cog check

# Bump version from commits, update CHANGELOG.md, tag vX.Y.Z
release:
    cog bump --auto
