FROM rust:1.97-bookworm AS builder
WORKDIR /app
ENV CARGO_BUILD_JOBS=2
COPY Cargo.toml Cargo.lock ./
COPY core/runtime/Cargo.toml core/runtime/
COPY core/wallets/Cargo.toml core/wallets/
COPY swap/Cargo.toml swap/
COPY otc/Cargo.toml otc/
COPY otc/crates/evernode-multisig/Cargo.toml otc/crates/evernode-multisig/
COPY otc/contracts/evm/tool/Cargo.toml otc/contracts/evm/tool/
COPY users/Cargo.toml users/
COPY b2b/Cargo.toml b2b/

# Cargo resolves the workspace lockfile using every manifest. Cache dependencies
# for just the requested executable, without loading sibling application sources.
ARG SERVICE
RUN set -eu; \
    for package in swap otc users b2b otc/crates/evernode-multisig otc/contracts/evm/tool; do \
        mkdir -p "$package/src"; echo "fn main(){}" > "$package/src/main.rs"; \
    done; \
    mkdir -p core/runtime/src core/wallets/src; \
    touch core/runtime/src/lib.rs core/wallets/src/lib.rs swap/src/lib.rs otc/src/lib.rs otc/crates/evernode-multisig/src/lib.rs; \
    cp swap/src/main.rs swap/build.rs; \
    cargo build --locked --release -p "pay3flow-$SERVICE" --bin "pay3flow-$SERVICE"

COPY core core
COPY ${SERVICE} ${SERVICE}
RUN touch core/runtime/src/lib.rs core/wallets/src/lib.rs swap/build.rs swap/src/lib.rs otc/src/lib.rs otc/crates/evernode-multisig/src/lib.rs "$SERVICE/src/main.rs" \
    && cargo build --locked --release -p "pay3flow-$SERVICE" --bin "pay3flow-$SERVICE" \
    && cp "target/release/pay3flow-$SERVICE" /app/server

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /app/server /usr/local/bin/server
COPY config.toml /app/config.toml
RUN mkdir -p /app/data
EXPOSE 8080
CMD ["/usr/local/bin/server"]
