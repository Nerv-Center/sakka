# Sakka — multi-stage container build
# Works with Podman and Docker. Build from the repo root:
#   podman build -t sakka .
#   docker build -t sakka .
#
# Run (mount a sakka project directory as /site):
#   podman run -v ./mysite:/site -p 4444:4444 sakka
#   docker run -v ./mysite:/site -p 4444:4444 sakka

# ---------- Stage 1: build ----------
FROM docker.io/library/rust:1-bookworm AS builder

# Node.js 20 for the CMS frontend build (triggered by build.rs in release)
# cmake is needed by libgit2-sys (vendored build)
RUN curl -fsSL https://deb.nodesource.com/setup_20.x | bash - \
    && apt-get install -y --no-install-recommends nodejs cmake \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build

# Frontend deps (cached unless package.json changes)
COPY web/package.json web/package-lock.json* web/
RUN cd web && npm ci

# Rust deps (cached unless Cargo.toml/lock change)
COPY engine/Cargo.toml engine/Cargo.lock* engine/
COPY engine/crates/ engine/crates/
RUN mkdir -p engine/src && echo "fn main() {}" > engine/src/main.rs \
    && cd engine && cargo fetch

# Full source
COPY web/ web/
COPY engine/ engine/

RUN cd engine && cargo build --release \
    && strip target/release/sakka

# ---------- Stage 2: runtime ----------
FROM docker.io/library/debian:bookworm-slim

# Fonts for Typst rendering + CA certs for HTTPS (S3, git remotes)
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    fontconfig \
    fonts-dejavu-core \
    fonts-liberation \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /build/engine/target/release/sakka /usr/local/bin/sakka

# Project directory — mount your sakka site here
VOLUME /site
WORKDIR /site

EXPOSE 4444

# Bind 0.0.0.0 so the port is reachable outside the container.
# Override CMD to pass extra flags: --port, --watch, etc.
ENTRYPOINT ["sakka"]
CMD ["serve", "--bind", "0.0.0.0"]
