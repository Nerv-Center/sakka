# Sakka — multi-stage container build
# Works with Podman and Docker. Build from the repo root:
#
#   podman build -t sakka .
#   podman run -v ./mysite:/site:Z -p 4444:4444 sakka
#
# Build args:
#   MEDIA_TOOLS=true — install avifenc + ffmpeg for image/video conversion
#
# All Cargo features (s3, analytics, monitor) are compiled in by default.
# Features are activated at runtime via sakka.toml configuration, not at
# build time. Users who want a minimal binary can fork and adjust features.

# ── Stage 1: frontend ────────────────────────────────────────────────────────
FROM docker.io/library/node:22-alpine AS frontend

WORKDIR /app

# Local workspace packages referenced by web/package.json
COPY effects/ effects/
COPY cards/ cards/

WORKDIR /app/web
# Use pnpm via corepack — the version is pinned in package.json's
# `packageManager` field so installs stay deterministic across the dev
# host, this image, and CI.
RUN corepack enable
COPY web/package.json web/pnpm-lock.yaml ./
RUN pnpm install --frozen-lockfile
COPY web/ ./
RUN pnpm run build

# ── Stage 2: backend ─────────────────────────────────────────────────────────
FROM docker.io/library/rust:1.94-bookworm AS backend

# Build deps for native crates (openssl, libgit2)
RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config libssl-dev cmake && \
    rm -rf /var/lib/apt/lists/*

WORKDIR /app

# Cache dependency compilation: workspace manifests + crate manifests first.
# The workspace root is the repo root (Cargo.toml + Cargo.lock).
COPY Cargo.toml Cargo.lock ./
COPY engine/Cargo.toml engine/Cargo.toml
COPY engine/crates/ engine/crates/
RUN mkdir -p engine/src && echo 'fn main() {}' > engine/src/main.rs && \
    cargo build --release --features s3,analytics,monitor && \
    rm -rf engine/src

# Copy real source + scaffold + pre-built frontend
COPY engine/src/ engine/src/
COPY engine/scaffold/ engine/scaffold/
COPY engine/build.rs engine/build.rs
COPY --from=frontend /app/web/dist web/dist

# Build the binary (strip + LTO configured in Cargo.toml release profile)
RUN touch engine/src/main.rs && \
    cargo build --release --features s3,analytics,monitor

# ── Stage 3: runtime (AlmaLinux — RHEL-compatible, small, security-patched) ─
# AlmaLinux 10-minimal ships glibc 2.39+; the binary built on rust:1.94-bookworm
# requires glibc >= 2.35, so AlmaLinux 9-minimal (glibc 2.34) crashes at startup
# with `GLIBC_2.35 not found`. shadow-utils provides useradd, which the 10-minimal
# image — unlike the 9-minimal one — no longer ships by default.
FROM docker.io/library/almalinux:10-minimal AS runtime

ARG MEDIA_TOOLS=false

# Core runtime deps
RUN microdnf install -y \
    openssl-libs ca-certificates libgcc shadow-utils \
    # Fonts for Typst rendering (PDF, SVG, images)
    fontconfig dejavu-sans-fonts liberation-fonts && \
    microdnf clean all

# Optional: media conversion tools (avifenc for AVIF, ffmpeg for video thumbnails)
RUN if [ "$MEDIA_TOOLS" = "true" ]; then \
        microdnf install -y epel-release && \
        microdnf install -y dnf && \
        dnf config-manager --set-enabled crb && \
        microdnf install -y libjxl-utils ffmpeg-free && \
        microdnf clean all && \
        rpm -e --nodeps dnf 2>/dev/null || true; \
    fi

COPY --from=backend /app/target/release/sakka /usr/local/bin/sakka

# Run as non-root user for security
RUN useradd -r -s /sbin/nologin -d /site sakka && \
    mkdir -p /site && chown sakka:sakka /site
USER sakka

# Project directory — mount your sakka site here
WORKDIR /site
VOLUME /site

EXPOSE 4444

ENTRYPOINT ["sakka"]
CMD ["serve", "--bind", "0.0.0.0"]
