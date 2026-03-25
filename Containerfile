# Sakka — multi-stage container build
# Works with Podman and Docker. Build from the repo root:
#
#   podman build -t sakka .
#   podman build -t sakka --build-arg S3=true .
#   podman build -t sakka --build-arg S3=true --build-arg MEDIA_TOOLS=true .
#
# Run (mount a sakka project directory as /site):
#   podman run -v ./mysite:/site:Z -p 4444:4444 sakka
#
# Build args:
#   S3=true         — enable S3 storage backend
#   ANALYTICS=true  — enable analytics module
#   MONITOR=true    — enable monitoring module
#   MEDIA_TOOLS=true — install avifenc + ffmpeg for image/video conversion

# ── Stage 1: frontend ────────────────────────────────────────────────────────
FROM docker.io/library/node:22-alpine AS frontend

WORKDIR /app/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

# ── Stage 2: backend ─────────────────────────────────────────────────────────
FROM docker.io/library/rust:1.89-bookworm AS backend

ARG S3=false
ARG ANALYTICS=false
ARG MONITOR=false

# Build deps for native crates (openssl, libgit2)
RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config libssl-dev cmake && \
    rm -rf /var/lib/apt/lists/*

WORKDIR /app/engine

# Build feature flags from args
RUN printf '' > /tmp/features.txt && \
    if [ "$S3" = "true" ]; then printf 's3,' >> /tmp/features.txt; fi && \
    if [ "$ANALYTICS" = "true" ]; then printf 'analytics,' >> /tmp/features.txt; fi && \
    if [ "$MONITOR" = "true" ]; then printf 'monitor,' >> /tmp/features.txt; fi

# Cache dependency compilation: manifests first
COPY engine/Cargo.toml engine/Cargo.lock ./
COPY engine/crates/ crates/
RUN mkdir src && echo 'fn main() {}' > src/main.rs && \
    FEATURES=$(cat /tmp/features.txt) && \
    if [ -n "$FEATURES" ]; then \
        cargo build --release --features "$FEATURES"; \
    else \
        cargo build --release; \
    fi && \
    rm -rf src

# Copy real source + scaffold + pre-built frontend
COPY engine/src/ src/
COPY engine/scaffold/ scaffold/
COPY engine/build.rs ./
COPY --from=frontend /app/web/dist /app/web/dist

# Build the binary (strip + LTO configured in Cargo.toml release profile)
RUN touch src/main.rs && \
    FEATURES=$(cat /tmp/features.txt) && \
    if [ -n "$FEATURES" ]; then \
        cargo build --release --features "$FEATURES"; \
    else \
        cargo build --release; \
    fi

# ── Stage 3: runtime (AlmaLinux — RHEL-compatible, small, security-patched) ─
FROM docker.io/library/almalinux:9-minimal AS runtime

ARG MEDIA_TOOLS=false

# Core runtime deps
RUN microdnf install -y \
    openssl-libs ca-certificates libgcc \
    # Fonts for Typst rendering (PDF, SVG, images)
    fontconfig dejavu-sans-fonts liberation-fonts && \
    microdnf clean all

# Optional: media conversion tools (avifenc for AVIF, ffmpeg for video thumbnails)
RUN if [ "$MEDIA_TOOLS" = "true" ]; then \
        microdnf install -y epel-release && \
        microdnf install -y libjxl-tools ffmpeg-free && \
        microdnf clean all; \
    fi

COPY --from=backend /app/engine/target/release/sakka /usr/local/bin/sakka

# Project directory — mount your sakka site here
WORKDIR /site
VOLUME /site

EXPOSE 4444

ENTRYPOINT ["sakka"]
CMD ["serve", "--bind", "0.0.0.0"]
