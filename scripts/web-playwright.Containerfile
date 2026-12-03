# The image `just test editor-browser` runs the editor's Playwright specs in:
# the pinned node image plus Chromium and its system libraries.
# Build it with `just web image`.
ARG NODE_IMAGE
FROM ${NODE_IMAGE}
ARG PLAYWRIGHT_VERSION
ENV PLAYWRIGHT_BROWSERS_PATH=/ms-playwright
RUN : "${PLAYWRIGHT_VERSION:?}" && apt-get update \
    && apt-get install -y --no-install-recommends sqlite3 ffmpeg git \
    && npx -y playwright@${PLAYWRIGHT_VERSION} install --with-deps chromium \
    && chmod -R a+rX /ms-playwright \
    && rm -rf /var/lib/apt/lists/* \
    && rm -rf /root/.npm
