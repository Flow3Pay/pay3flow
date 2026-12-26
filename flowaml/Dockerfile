FROM rust:1.97-bookworm AS builder
WORKDIR /app
COPY flowaml/Cargo.toml flowaml/Cargo.lock ./
COPY flowaml/src ./src
COPY flowaml/migrations ./migrations
RUN cargo build --release --locked --bin flowaml && strip target/release/flowaml

FROM debian:bookworm-slim
COPY --from=builder /app/target/release/flowaml /usr/local/bin/flowaml
USER 65534:65534
ENTRYPOINT ["/usr/local/bin/flowaml"]
