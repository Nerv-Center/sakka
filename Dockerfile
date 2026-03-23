# ── Build stage: frontend ──────────────────────────────────────────────────
FROM node:22-alpine AS frontend

WORKDIR /app/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

# ── Build stage: backend ──────────────────────────────────────────────────
# Build environment only — does not ship. Official Rust image is Debian-based
# but the runtime image (below) uses AlmaLinux for better security patching.
FROM rust:1.89-bookworm AS backend

ARG S3=false
ARG ANALYTICS=false
ARG MONITOR=false

# Install build deps for native crates (openssl, libgit2, etc.)
RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config libssl-dev cmake && \
    rm -rf /var/lib/apt/lists/*

WORKDIR /app/engine

# Build feature flags string from build args
RUN echo -n "" > /tmp/features.txt && \
    if [ "$S3" = "true" ]; then echo -n "s3," >> /tmp/features.txt; fi && \
    if [ "$ANALYTICS" = "true" ]; then echo -n "analytics," >> /tmp/features.txt; fi && \
    if [ "$MONITOR" = "true" ]; then echo -n "monitor," >> /tmp/features.txt; fi

# Cache dependency compilation: copy manifests first, then build deps
COPY engine/Cargo.toml engine/Cargo.lock ./
COPY engine/crates/ crates/
# Create a dummy main.rs so cargo can resolve the workspace
RUN mkdir src && echo 'fn main() {}' > src/main.rs && \
    FEATURES=$(cat /tmp/features.txt) && \
    if [ -n "$FEATURES" ]; then \
        cargo build --release --features "$FEATURES"; \
    else \
        cargo build --release; \
    fi && \
    rm -rf src

# Copy real source + embedded scaffold
COPY engine/src/ src/
COPY engine/scaffold/ scaffold/
COPY engine/build.rs ./
# Copy frontend dist for embedding
COPY --from=frontend /app/web/dist /app/web/dist

# Build the actual binary
RUN touch src/main.rs && \
    FEATURES=$(cat /tmp/features.txt) && \
    if [ -n "$FEATURES" ]; then \
        cargo build --release --features "$FEATURES"; \
    else \
        cargo build --release; \
    fi

# ── Runtime stage (AlmaLinux — RHEL-compatible) ────────
FROM almalinux:9-minimal AS runtime

ARG CJXL=false

RUN microdnf install -y openssl-libs ca-certificates libgcc && \
    microdnf clean all

# Install libjxl-tools for JPEG XL conversion (optional)
RUN if [ "$CJXL" = "true" ]; then \
        microdnf install -y epel-release && \
        microdnf install -y libjxl-tools && \
        microdnf clean all; \
    fi

COPY --from=backend /app/engine/target/release/sakka /usr/local/bin/sakka

# Default project directory
WORKDIR /site
VOLUME /site

EXPOSE 4444

ENTRYPOINT ["sakka"]
CMD ["serve", "--bind", "0.0.0.0"]
