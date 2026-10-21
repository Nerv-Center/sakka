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
#   MEDIA_TOOLS  - true to install AVIF/JPEG XL and RPM Fusion free FFmpeg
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

# Select the pre-built executable outside the runtime image. Removing staged
# binaries in a later runtime layer would still retain their original bytes.
# A single-arch context needs only its matching dist/sakka-linux-* file.
FROM docker.io/library/almalinux:10-minimal AS binary-select
ARG TARGETARCH
COPY dist/sakka-linux-* /tmp/bins/
RUN ARCH="${TARGETARCH:-$(uname -m | sed -e 's/x86_64/amd64/' -e 's/aarch64/arm64/')}" && \
    case "$ARCH" in \
      amd64) BIN_NAME=sakka-linux-x86_64 ;; \
      arm64) BIN_NAME=sakka-linux-aarch64 ;; \
      *) echo "unsupported arch: $ARCH (TARGETARCH=${TARGETARCH:-unset})" >&2; exit 1 ;; \
    esac && \
    cp "/tmp/bins/${BIN_NAME}" /sakka && \
    chmod 0755 /sakka

# ── Offline Tinymist LSP (native build for the image platform) ────────────
# Use the same pinned source, patch, tests and version check as development.
# Only the executable enters the runtime image. Buildx runs this stage for
# each requested platform; native arm64 Podman builds use it unchanged.
FROM docker.io/library/rust:1.94-bookworm AS tinymist-build
RUN apt-get update -qq && apt-get install -y --no-install-recommends python3 git && \
    rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY scripts/_tinymist.py scripts/_tinymist.py
COPY scripts/tinymist/offline.patch scripts/tinymist/offline.patch
COPY scripts/tinymist/build.patch scripts/tinymist/build.patch
RUN python3 scripts/_tinymist.py --build-dir /build/tinymist --output /out/tinymist-sakka

# ── Runtime (AlmaLinux — RHEL-compatible, small, security-patched) ──────────
# Keep the runtime's glibc newer than the Bookworm builder's. shadow-utils
# supplies useradd for the unprivileged runtime account.
FROM docker.io/library/almalinux:10-minimal AS runtime

ARG MEDIA_TOOLS=false

# Core runtime deps
RUN microdnf install -y \
    openssl-libs ca-certificates libgcc shadow-utils \
    # Fonts for Typst rendering (PDF, SVG, images)
    fontconfig dejavu-sans-fonts liberation-fonts && \
    microdnf clean all

# Optional: AVIF/JPEG XL and FFmpeg with the H.264 encoder used by Sakka.
# EPEL's ffmpeg-free omits libx264. Pin the RPM Fusion free EL10 signing key
# and verify the repository package as well as the packages it supplies.
RUN if [ "$MEDIA_TOOLS" = "true" ]; then \
        microdnf install -y epel-release && \
        microdnf install -y dnf curl-minimal && \
        dnf config-manager --set-enabled crb && \
        curl --fail --location --proto '=https' --proto-redir '=https' \
            https://download1.rpmfusion.org/free/el/RPM-GPG-KEY-rpmfusion-free-el-10 \
            -o /tmp/rpmfusion-free.key && \
        printf '%s  %s\n' \
            014cf06a6313bde15157f26effdb3658df2cf6929902e4cbb3b5b1cb59d46152 \
            /tmp/rpmfusion-free.key | sha256sum --check - && \
        rpm --import /tmp/rpmfusion-free.key && \
        dnf install -y --setopt=localpkg_gpgcheck=1 \
            https://download1.rpmfusion.org/free/el/rpmfusion-free-release-10.noarch.rpm && \
        dnf install -y libavif-tools libjxl-utils ffmpeg && \
        command -v avifenc && command -v cjxl && \
        command -v ffmpeg && command -v ffprobe && \
        ffmpeg -hide_banner -encoders | grep -w libx264 && \
        ffmpeg -hide_banner -encoders | grep -w libsvtav1 && \
        rm /tmp/rpmfusion-free.key && \
        dnf clean all && microdnf clean all; \
    fi

# The binary is pre-built by CI (web/dist + scaffold are already embedded via
# RustEmbed + include_dir at compile time, so no separate COPYs needed).
COPY --from=binary-select /sakka /usr/local/bin/sakka

# Tinymist LSP for the kanri editor (syntax/hover/completion/diagnostics).
# The authenticated editor starts it through the confined worker launcher.
COPY --from=tinymist-build /out/tinymist-sakka /usr/local/bin/tinymist-sakka
RUN /usr/local/bin/tinymist-sakka --version | grep -Fx 'sakka-offline: 1'

# Pin the resolved binary explicitly. /usr/local/bin is on PATH, so the
# fallback resolution would find it anyway — but the explicit pin documents
# the runtime expectation in the Containerfile itself and survives PATH
# mutations in derived images.
ENV SAKKA_TINYMIST_PATH=/usr/local/bin/tinymist-sakka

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
