# Common dev commands. Install `just` (https://github.com/casey/just) then run `just`.

set dotenv-load := true

# List recipes
default:
    @just --list

# Run dev server with auto-reload (requires `cargo install cargo-watch`)
dev:
    cargo watch -q -x 'run'

# Run dev server once (no reload)
run:
    cargo run

# Type-check without producing a binary
check:
    cargo check --all-targets

# Run tests
test:
    cargo test --all-targets -- --nocapture

# Format
fmt:
    cargo fmt --all

# Format check (CI uses this)
fmt-check:
    cargo fmt --all -- --check

# Lint
lint:
    cargo clippy --all-targets --all-features -- -D warnings

# Full pre-push gate
ci: fmt-check lint test

# Build a release binary
build-release:
    cargo build --release

# Build the production Docker image
docker-build:
    docker build -t vara-be:latest .

# Tail the local backend log if running via `nohup ./target/debug/be > /tmp/vara-be.log`
tail:
    tail -f /tmp/vara-be.log
