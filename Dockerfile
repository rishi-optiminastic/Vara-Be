# syntax=docker/dockerfile:1.7

# ---------- builder ----------
FROM rust:1.88-slim-bookworm AS builder

# System deps for rustls + reqwest
RUN apt-get update \
 && apt-get install -y --no-install-recommends pkg-config ca-certificates \
 && rm -rf /var/lib/apt/lists/*

WORKDIR /app

# Cache deps separately from source. Manifests first → fetch → THEN copy source.
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && \
    cargo build --release && \
    rm -rf src target/release/deps/be* target/release/be*

COPY src ./src
RUN cargo build --release

# ---------- runtime ----------
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates tini \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --no-create-home --uid 10001 app

WORKDIR /app
COPY --from=builder /app/target/release/be /usr/local/bin/be

USER app
EXPOSE 8000
ENV BIND_ADDR=0.0.0.0:8000 \
    RUST_LOG=info,sqlx=warn \
    LOG_FORMAT=json

# tini reaps zombies and forwards SIGTERM to the binary so graceful shutdown works.
ENTRYPOINT ["/usr/bin/tini", "--"]
CMD ["/usr/local/bin/be"]

HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD wget -qO- http://127.0.0.1:8000/healthz || exit 1
