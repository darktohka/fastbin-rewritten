# syntax=docker/dockerfile:1

# ---- frontend --------------------------------------------------------------
FROM oven/bun:1-alpine AS web
WORKDIR /src/frontend
COPY frontend/package.json frontend/bun.lock ./
RUN bun install --frozen-lockfile
COPY frontend/ ./
# vite.config.ts writes its output to /src/dist (outDir "../dist").
RUN bun run build

# ---- backend ---------------------------------------------------------------
FROM rust:1-alpine AS backend

# aws-lc-sys (via reqwest 0.13 rustls) needs cmake and a C toolchain.
# ca-certificates is copied into the scratch image for rustls-platform-verifier.
RUN apk add --no-cache build-base cmake perl ca-certificates linux-headers
WORKDIR /src
COPY Cargo.toml Cargo.lock ./

# Warm the dependency cache with a dummy crate, then rebuild the real sources.
RUN mkdir -p src \
    && printf 'fn main() {}\n' > src/main.rs \
    && printf '\n' > src/lib.rs \
    && cargo build --release --locked \
    && rm -rf src
COPY src ./src

RUN find src -type f -exec touch {} + \
    && cargo rustc --release --locked --bin fastbin -- -C target-feature=+crt-static

# ---- runtime ---------------------------------------------------------------
FROM scratch
COPY --from=backend /src/target/release/fastbin /fastbin
COPY --from=web /src/dist /app/dist
COPY README.md /app/README.md
COPY --from=backend /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt

WORKDIR /app
ENV DIST_DIR=/app/dist \
    LOG_DIR=/logs \
    ABOUT_FILE=/app/README.md \
    PORT=3000 \
    SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt

EXPOSE 3000
ENTRYPOINT ["/fastbin"]
