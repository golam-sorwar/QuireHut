# The Linux machine of `node scripts/platforms.mjs`. The versions and the list of packages come from ci.yml, so this
# file names none of its own. Sources and build results stay outside, because an image with them would be made again
# after every change.
# Two of them are only names here, so that Docker does not warn about an empty one.
ARG RUST=1
ARG NODE=26
FROM rust:${RUST}-slim-bookworm AS rust
FROM node:${NODE}-bookworm-slim AS node

FROM ubuntu:24.04
ARG PACKAGES
# What the machines of GitHub have already, and what packaging needs.
RUN apt-get update \
  && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    build-essential ca-certificates curl file git libayatana-appindicator3-dev librsvg2-dev libssl-dev lsof mold patchelf \
    pkgconf procps python3-venv squashfs-tools xdg-utils xz-utils ${PACKAGES} \
  && rm -rf /var/lib/apt/lists/*

COPY --from=rust /usr/local/rustup /usr/local/rustup
COPY --from=rust /usr/local/cargo/bin /usr/local/cargo/bin
COPY --from=node /usr/local /usr/local
ENV RUSTUP_HOME=/usr/local/rustup PATH=/opt/python/bin:/usr/local/cargo/bin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
RUN rustup component add clippy

ARG PNPM
ARG NEXTEST
ARG NEXTEST_ARM64
ARG NEXTEST_AMD64
RUN set -eu; \
  case "$(uname -m)" in \
    aarch64) sum=$NEXTEST_ARM64 ;; \
    x86_64) sum=$NEXTEST_AMD64 ;; \
  esac; \
  name="cargo-nextest-$NEXTEST-$(uname -m)-unknown-linux-gnu.tar.gz"; \
  curl -fsSL --retry 3 -o /tmp/nextest.tar.gz "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-$NEXTEST/$name"; \
  echo "$sum  /tmp/nextest.tar.gz" | sha256sum -c -; \
  tar -xzf /tmp/nextest.tar.gz -C /usr/local/cargo/bin; \
  rm /tmp/nextest.tar.gz; \
  npm install --global "pnpm@$PNPM"; \
  python3 -m venv /opt/python; \
  /opt/python/bin/python3 -m pip install --no-cache-dir python-docx python-pptx openpyxl pillow numpy

# Tests of folders that cannot be written mean nothing for an administrator.
RUN useradd --create-home --uid 1001 builder \
  && mkdir -p /work /cache/cargo /cache/target /cache/pnpm \
  && chown -R builder /work /cache
ENV CARGO_HOME=/cache/cargo CARGO_TARGET_DIR=/cache/target pnpm_config_store_dir=/cache/pnpm \
  LANG=C.UTF-8
USER builder
WORKDIR /work
