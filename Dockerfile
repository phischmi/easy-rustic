# syntax=docker/dockerfile:1.7
#
# Multi-stage build. The build stage runs natively on the build machine
# ($BUILDPLATFORM, e.g. arm64 on Apple Silicon) and cross-compiles to musl
# with cargo-zigbuild, so no QEMU emulation is involved:
#
#   docker buildx build --platform linux/amd64 -t <name>:latest --load .
#
# Shared with the sibling repository (see CLAUDE.md): keep everything outside
# the "project-specific" blocks identical in both.

ARG RUST_VERSION=1.100
# >>> project-specific
ARG ALPINE_VERSION=3.25
# Newest Postgres client: it dumps every server up to this major version.
ARG PG_MAJOR=19
# <<< project-specific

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
# >>> project-specific
# <<< project-specific

# The binary name comes from Cargo.toml, so the product name lives in one place.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,sharing=locked \
    name="$(sed -n 's/^name = "\(.*\)"/\1/p' Cargo.toml | head -n1)" \
 && cargo zigbuild --release --locked --target "$(cat /rust-target)" \
 && cp "target/$(cat /rust-target)/release/$name" /app

# >>> project-specific
# ---------------------------------------------------------------------------

FROM --platform=$BUILDPLATFORM alpine:${ALPINE_VERSION} AS certs
RUN apk add --no-cache ca-certificates tzdata

# pg_dump/pg_restore for the database dumps and the ssh client for SFTP
# targets, installed for the target architecture without running anything of
# it (no QEMU). The newest Postgres client reads every older server. ssh keeps
# the server keys it has seen under /data, so they survive a new container.
FROM --platform=$BUILDPLATFORM alpine:${ALPINE_VERSION} AS pg
ARG TARGETARCH
ARG PG_MAJOR
RUN arch="$(case "$TARGETARCH" in amd64) echo x86_64 ;; arm64) echo aarch64 ;; esac)" \
 && apk add --no-cache --no-scripts --initdb --root /pg --arch "$arch" \
      --keys-dir "/usr/share/apk/keys/$arch" --repositories-file /etc/apk/repositories \
      "postgresql${PG_MAJOR}-client" openssh-client-default openssh-keygen \
 && mkdir -p /pg/etc/ssh \
 && printf '\nHost *\n    UserKnownHostsFile /data/ssh/known_hosts\n    ServerAliveInterval 30\n    ServerAliveCountMax 4\n' \
      >> /pg/etc/ssh/ssh_config \
 && rm -rf /pg/etc/apk /pg/lib/apk /pg/var /pg/dev /pg/proc /pg/sys

FROM alpine:${ALPINE_VERSION}
ARG PG_MAJOR
LABEL org.opencontainers.image.description="Simple web UI for backups with rustic (restic-compatible) and Home Assistant integration" \
      org.opencontainers.image.licenses="AGPL-3.0-or-later"

COPY --from=certs /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
# rustic reads TZ from the system time zone database for snapshot times.
COPY --from=certs /usr/share/zoneinfo /usr/share/zoneinfo
COPY --from=pg /pg/ /
ENV PATH="/usr/libexec/postgresql${PG_MAJOR}:$PATH"
COPY --from=builder /app /app

# Runs as root: it must read files of any owner. Drop capabilities in
# compose.yml (see README).
VOLUME ["/data"]
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 CMD ["/app", "healthcheck"]
ENTRYPOINT ["/app"]
CMD ["serve"]
# <<< project-specific
