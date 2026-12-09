# syntax=docker/dockerfile:1.7
#
# Multi-stage build. Everything runs natively on the build machine
# ($BUILDPLATFORM): Rust cross-compiles to musl with cargo-zigbuild, restic is
# downloaded for the target architecture. No QEMU emulation needed:
#
#   docker buildx build --platform linux/amd64 -t easy-restic:latest --load .

ARG RUST_VERSION=1.100
ARG ALPINE_VERSION=3.24

FROM --platform=$BUILDPLATFORM rust:${RUST_VERSION}-slim-trixie AS builder
ARG TARGETARCH
ARG CARGO_ZIGBUILD_VERSION=0.24.1

RUN apt-get update \
 && apt-get install -y --no-install-recommends python3-pip ca-certificates \
 && pip3 install --break-system-packages --no-cache-dir "cargo-zigbuild==${CARGO_ZIGBUILD_VERSION}" \
 && rm -rf /var/lib/apt/lists/*

RUN case "$TARGETARCH" in \
      amd64) echo x86_64-unknown-linux-musl  > /rust-target ;; \
      arm64) echo aarch64-unknown-linux-musl > /rust-target ;; \
      *) echo "unsupported TARGETARCH $TARGETARCH" >&2; exit 1 ;; \
    esac \
 && rustup target add "$(cat /rust-target)"

WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY migrations ./migrations
COPY templates ./templates
COPY static ./static
COPY src ./src

# The binary name comes from Cargo.toml, so the product name lives in one place.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,sharing=locked \
    name="$(sed -n 's/^name = "\(.*\)"/\1/p' Cargo.toml | head -n1)" \
 && cargo zigbuild --release --locked --target "$(cat /rust-target)" \
 && cp "target/$(cat /rust-target)/release/$name" /app

# ---------------------------------------------------------------------------
# restic, pinned and checksum-verified. After changing the version, re-record
# the fixtures in tests/fixtures/restic and run the tests.

FROM --platform=$BUILDPLATFORM alpine:${ALPINE_VERSION} AS restic
ARG TARGETARCH
ARG RESTIC_VERSION=0.20.0
ARG RESTIC_SHA256_AMD64=0ccd9fa7885074a24603b051e01bf9bd8b5e45d6a1791e9d9887e9e9372107f7
ARG RESTIC_SHA256_ARM64=1188daded239bccb5952a01d2ad33e77a0d3dc34f9d9fc1e7fdda618d44938ef
RUN case "$TARGETARCH" in \
      amd64) sum="$RESTIC_SHA256_AMD64" ;; \
      arm64) sum="$RESTIC_SHA256_ARM64" ;; \
      *) echo "unsupported TARGETARCH $TARGETARCH" >&2; exit 1 ;; \
    esac \
 && wget -qO /tmp/restic.bz2 "https://github.com/restic/restic/releases/download/v${RESTIC_VERSION}/restic_${RESTIC_VERSION}_linux_${TARGETARCH}.bz2" \
 && echo "${sum}  /tmp/restic.bz2" | sha256sum -c - \
 && bunzip2 -c /tmp/restic.bz2 > /restic \
 && chmod 755 /restic

# ---------------------------------------------------------------------------

FROM alpine:${ALPINE_VERSION}
LABEL org.opencontainers.image.description="Simple web UI for restic backups with Home Assistant integration" \
      org.opencontainers.image.licenses="AGPL-3.0-or-later"

COPY --from=restic /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=restic /restic /usr/local/bin/restic
COPY --from=builder /app /app

# Runs as root: it must read files of any owner. Drop capabilities in
# compose.yml (see README).
VOLUME ["/data"]
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 CMD ["/app", "healthcheck"]
ENTRYPOINT ["/app"]
CMD ["serve"]
