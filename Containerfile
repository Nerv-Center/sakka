# Sakka — runtime container assembly
# Works with Podman, Docker, Docker Buildx, and Kaniko. The binary is pre-built
# by CI (the build-amd64 / build-arm64 woodpecker steps) and placed in
# dist/. This Containerfile assembles a slim runtime image around it.
# Multi-arch local/self-hosted builds can use buildx, which sets TARGETARCH
# automatically per platform. Hosted Codeberg CI publishes the amd64 image with
# Kaniko and passes TARGETARCH=amd64 because privileged buildx is unavailable.
# arm64 deployments use the signed sakka-linux-aarch64 release binary.
#
# Build args:
#   TARGETARCH   - amd64 or arm64 (auto-set by buildx; explicit in Kaniko CI)
#   MEDIA_TOOLS  - true to install libjxl-utils + ffmpeg-free for image/video
#
# Local single-arch build (after `cargo build --release` makes target/release/sakka):
#
#   mkdir -p dist && cp target/release/sakka dist/sakka-linux-x86_64
#   podman build --build-arg MEDIA_TOOLS=true -t sakka .
#   podman run -v ./mysite:/site:Z -p 4444:4444 sakka
#
# Local multi-arch build (requires buildx + QEMU emulation set up):
#
#   docker buildx build --platform linux/amd64,linux/arm64 \
#       --build-arg MEDIA_TOOLS=true -t sakka:multi .
#
# All Cargo features (s3, analytics, monitor) are compiled into the binary
# at CI build time. Features are activated at runtime via sakka.toml.

# ── Tinymist LSP (download + verify, multi-arch) ────────────────────────────
#
# Pinned to a known release. The sha256 values are pasted from upstream's
# `*.sha256` files. To bump:
#   1. Pick a new version from https://github.com/Myriad-Dreamin/tinymist/releases
#   2. Replace TINYMIST_VERSION below
#   3. Replace BOTH sha256 values with the contents of the matching .sha256 files
#   4. Rebuild and verify `tinymist --version` matches inside the image
#
# Keep TINYMIST_VERSION in lockstep with `scripts/_tinymist.py:TINYMIST_VERSION` so dev
# and prod use the same LSP build — different LSP versions can have different
# sandbox semantics (security-relevant).
FROM docker.io/library/almalinux:10-minimal AS tinymist-fetch

ARG TARGETARCH
ARG TINYMIST_VERSION=0.14.10
ARG TINYMIST_SHA256_AMD64=235301eb14c46f35dac1cb014e5c09f2bac131d315ad8f8713c5df6b355c1a41
ARG TINYMIST_SHA256_ARM64=3dc0bf16246dfbc8510c277d1bcc5f204c393d365059110a51471ffc66fd1600

RUN microdnf install -y curl tar gzip && \
    case "${TARGETARCH:-amd64}" in \
      amd64)  ARCH="x86_64";   SHA="${TINYMIST_SHA256_AMD64}" ;; \
      arm64)  ARCH="aarch64";  SHA="${TINYMIST_SHA256_ARM64}" ;; \
      *) echo "unsupported TARGETARCH: ${TARGETARCH}" >&2; exit 1 ;; \
    esac && \
    URL="https://github.com/Myriad-Dreamin/tinymist/releases/download/v${TINYMIST_VERSION}/tinymist-${ARCH}-unknown-linux-musl.tar.gz" && \
    curl -fsSL --proto '=https' --tlsv1.2 -o /tmp/tinymist.tar.gz "${URL}" && \
    echo "${SHA}  /tmp/tinymist.tar.gz" | sha256sum -c - && \
    tar -xzf /tmp/tinymist.tar.gz -C /tmp && \
    mv "/tmp/tinymist-${ARCH}-unknown-linux-musl/tinymist" /usr/local/bin/tinymist && \
    chmod 0755 /usr/local/bin/tinymist && \
    /usr/local/bin/tinymist --version | grep -q "${TINYMIST_VERSION}" && \
    rm -rf /tmp/tinymist.tar.gz /tmp/tinymist-${ARCH}-unknown-linux-musl

# ── Runtime (AlmaLinux — RHEL-compatible, small, security-patched) ──────────
# AlmaLinux 10-minimal ships glibc 2.39+; binaries built on rust:1.94-bookworm
# require glibc >= 2.35, so AlmaLinux 9-minimal (glibc 2.34) would crash at
# startup with `GLIBC_2.35 not found`. shadow-utils provides useradd, which
# the 10-minimal image — unlike the 9-minimal one — no longer ships by default.
FROM docker.io/library/almalinux:10-minimal AS runtime

ARG MEDIA_TOOLS=false
ARG TARGETARCH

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

# The binary is pre-built by CI (web/dist + scaffold are already embedded via
# RustEmbed + include_dir at compile time, so no separate COPYs needed).
# Both arch binaries get COPYd into staging; the RUN below selects the one
# matching the buildx-set TARGETARCH and discards the other. For single-arch
# builds (local podman build), only one of the dist/sakka-linux-* paths needs
# to exist — the missing one becomes a COPY of an empty glob, which Docker/
# Podman tolerates with the wildcard form.
COPY dist/sakka-linux-* /tmp/bins/
RUN ARCH="${TARGETARCH:-$(uname -m | sed -e 's/x86_64/amd64/' -e 's/aarch64/arm64/')}" && \
    case "$ARCH" in \
      amd64) BIN_NAME=sakka-linux-x86_64 ;; \
      arm64) BIN_NAME=sakka-linux-aarch64 ;; \
      *) echo "unsupported arch: $ARCH (TARGETARCH=${TARGETARCH:-unset})" >&2; exit 1 ;; \
    esac && \
    cp "/tmp/bins/${BIN_NAME}" /usr/local/bin/sakka && \
    chmod 0755 /usr/local/bin/sakka && \
    rm -rf /tmp/bins

# Tinymist LSP for the kanri editor (syntax/hover/completion/diagnostics).
# Coupled with `engine/src/api/auth.rs::lsp_ticket` role gate (commit c3a44e4):
# the role gate keeps authors out of the LSP, the binary install closes the
# 503 the editor was serving for editors+admins.
COPY --from=tinymist-fetch /usr/local/bin/tinymist /usr/local/bin/tinymist

# Pin the resolved binary explicitly. /usr/local/bin is on PATH, so the
# fallback resolution would find it anyway — but the explicit pin documents
# the runtime expectation in the Containerfile itself and survives PATH
# mutations in derived images.
ENV SAKKA_TINYMIST_PATH=/usr/local/bin/tinymist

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
