# syntax=docker/dockerfile:1
# SuperMorph image: the server, the built web UI, the metadata helper and a
# Java 21 runtime (Temurin: Oracle's JDK can't sign patched APKs).
# Build: docker build -t supermorph . (or docker compose build)

# The web UI and the helper are the same on every platform: build them once.
FROM --platform=$BUILDPLATFORM oven/bun:1.4.4-slim AS web
WORKDIR /src/web
COPY web/package.json web/bun.lock ./
RUN --mount=type=cache,target=/root/.bun/install/cache bun install --frozen-lockfile
COPY web/ ./
# --bun runs Vite on Bun itself: the image has no Node.
RUN bun --bun run build

FROM --platform=$BUILDPLATFORM eclipse-temurin:21-jdk AS helper
# The helper compiles against the patcher inside morphe-desktop; at run time
# it uses whichever morphe-desktop the server has installed.
ARG MORPHE_DESKTOP_VERSION=latest
WORKDIR /src/helper
COPY helper/ ./
RUN set -eu; \
    if [ "$MORPHE_DESKTOP_VERSION" = latest ]; then sh build.sh; else \
      mkdir -p build && \
      curl -fsSL -o build/morphe-desktop.jar \
        "https://github.com/MorpheApp/morphe-desktop/releases/download/v${MORPHE_DESKTOP_VERSION}/morphe-desktop-${MORPHE_DESKTOP_VERSION}-all.jar" && \
      sh build.sh build/morphe-desktop.jar; \
    fi

# The server, cross-compiled for the target platform.
FROM --platform=$BUILDPLATFORM tonistiigi/xx:1.6.1 AS xx
FROM --platform=$BUILDPLATFORM rust:1-bookworm AS server
COPY --from=xx / /
# apt's caches live in cache mounts, not layers (Debian's docker-clean hook
# would empty them after every install).
RUN rm -f /etc/apt/apt.conf.d/docker-clean; \
    echo 'Binary::apt::APT::Keep-Downloaded-Packages "true";' > /etc/apt/apt.conf.d/keep-cache
RUN --mount=type=cache,target=/var/cache/apt,sharing=locked \
    --mount=type=cache,target=/var/lib/apt,sharing=locked \
    apt-get update && apt-get install -y --no-install-recommends clang lld
ARG TARGETPLATFORM
RUN --mount=type=cache,target=/var/cache/apt,sharing=locked \
    --mount=type=cache,target=/var/lib/apt,sharing=locked \
    xx-apt-get install -y --no-install-recommends gcc libc6-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock rustfmt.toml ./
COPY .cargo .cargo
COPY crates crates
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,id=target-$TARGETPLATFORM \
    set -eu; \
    xx-cargo build --release --locked -p supermorph; \
    bin="target/$(xx-cargo --print-target-triple)/release/supermorph"; \
    xx-verify "$bin"; \
    cp "$bin" /supermorph

# The JDK, not the JRE: signing the F-Droid index uses jdk.security.jarsigner
# (module jdk.jartool), which the JRE leaves out.
FROM eclipse-temurin:21-jdk AS runtime
LABEL org.opencontainers.image.title="SuperMorph" \
      org.opencontainers.image.description="Self-hosted server that patches Android apps with Morphe and serves them to your devices"
# The base image's "ubuntu" user has UID 1000; the app takes it over.
RUN userdel --remove ubuntu 2>/dev/null || true; \
    useradd --system --uid 1000 --home-dir /data --create-home supermorph
# Read-only for the app (owned by root); only /data is written.
COPY --link --from=server /supermorph /usr/local/bin/supermorph
COPY --link --from=web /src/web/build /app/web
COPY --link --from=helper /src/helper/build/supermorph-helper.jar /app/supermorph-helper.jar
ENV DATA_DIR=/data \
    WEB_DIR=/app/web \
    HELPER_JAR=/app/supermorph-helper.jar \
    JAVA_BIN=java \
    BIND=0.0.0.0:8080
USER supermorph
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s \
    CMD ["bash", "-c", "exec 3<>/dev/tcp/127.0.0.1/8080 && printf 'GET /healthz HTTP/1.0\\r\\n\\r\\n' >&3 && grep -q ok <&3"]
ENTRYPOINT ["supermorph"]
