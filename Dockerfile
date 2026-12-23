# Multi-stage build optimized for Cloud Run and container hosting
FROM rust:1-bookworm AS builder

WORKDIR /app
COPY Cargo.toml ./
# Cache dependencies cleanly before copying full source
RUN mkdir -p src && printf 'fn main() {}\n' > src/main.rs
RUN cargo build --release && rm -rf src

COPY src ./src
RUN touch src/main.rs && cargo build --release

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=builder /app/target/release/tetris-party-omega /usr/local/bin/tetris-party-omega
COPY frontend ./frontend

ENV PORT=8080
ENV STATIC_DIR=/app/frontend
EXPOSE 8080

CMD ["tetris-party-omega"]
