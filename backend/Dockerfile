FROM rust:1.97-bookworm AS builder
WORKDIR /app

COPY backend/Cargo.toml backend/Cargo.lock backend/
COPY backend/crates backend/crates
RUN mkdir -p backend/src && echo "fn main(){}" > backend/src/main.rs \
    && cp backend/src/main.rs backend/build.rs \
    && touch backend/src/lib.rs backend/src/otc_lib.rs \
    && CARGO_BUILD_JOBS=2 cargo build --locked --release --bin pay3flow-backend --manifest-path backend/Cargo.toml \
    && rm -rf backend/src
# Copy application inputs together to avoid repeated snapshots of the large
# dependency layer on the production host.
COPY backend backend
RUN touch backend/build.rs backend/src/main.rs backend/src/lib.rs backend/src/otc_lib.rs && CARGO_BUILD_JOBS=2 cargo build --locked --release --bin pay3flow-backend --manifest-path backend/Cargo.toml

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /app/backend/target/release/pay3flow-backend /usr/local/bin/pay3flow-backend
COPY config.toml /app/config.toml
RUN mkdir -p /app/data
EXPOSE 8080
CMD ["pay3flow-backend"]
