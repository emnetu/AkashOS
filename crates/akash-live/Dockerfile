# Optional, separate image. Build with the repository root as context.
FROM rust:1.100.1-slim-trixie@sha256:bdf548b9314415469f081d13981d641e7720fb716ca288af2006993cdf8fd819 AS base
ENV RUSTUP_TOOLCHAIN=1.100.1 CARGO_BUILD_JOBS=3 CC_aarch64_unknown_linux_musl=musl-gcc
RUN apt-get update -q \
 && apt-get install -yq --no-install-recommends musl-tools \
 && rustup target add "$(uname -m)-unknown-linux-musl"
ENV CARGO_HOME=/cargo
WORKDIR /src

# --locked needs every member's manifest and target names, not its code.
# Only the two crates copied below participate in the release build.
FROM base AS manifests
RUN --mount=type=bind,target=/repo \
    cd /repo && cp --parents Cargo.toml Cargo.lock rust-toolchain.toml crates/*/Cargo.toml /src \
 && find crates -maxdepth 3 -type f \( -name lib.rs -o -name main.rs -o -name build.rs -o -path '*/benches/*.rs' \) \
      -exec cp --parents --attributes-only -t /src {} +

FROM base AS build
COPY --from=manifests /src/ .
COPY crates/akash-kernel crates/akash-kernel
COPY crates/akash-proto crates/akash-proto
# Cached artifacts may be newer than the checkout. Cargo compares file times.
RUN --mount=type=cache,id=akash-cargo,target=/cargo \
    --mount=type=cache,id=akash-pty,target=/src/target,sharing=locked \
    set -eu; target="$(uname -m)-unknown-linux-musl"; \
    find crates -type f -exec touch {} +; \
    cargo build --locked --release --target "$target" -p akash-kernel --features pty-worker --bin akash-pty; \
    install -D "target/$target/release/akash-pty" /out/akash-pty

# Exercise the real HTTP router, bridge and PTY. No test code in either product.
FROM base AS tests
ENV CARGO_PROFILE_TEST_DEBUG=0
COPY . .
# Discard old akashd test hashes before selecting the smoke executable.
RUN --mount=type=cache,id=akash-cargo,target=/cargo \
    --mount=type=cache,id=akash-live-tests,target=/src/target,sharing=locked \
    set -eu; target="$(uname -m)-unknown-linux-musl"; \
    find crates -type f -exec touch {} +; \
    cargo test --locked --target "$target" -p akash-kernel --features pty-worker \
        --lib --bin akash-pty -- pty:: sandbox::tests worker::tests; \
    cargo clean --locked --target "$target" -p akashd; \
    cargo test --locked --target "$target" -p akashd --test service --no-run; \
    install "$(find "target/$target/debug" -type f -name 'service-*' -executable)" /service-test

FROM scratch AS test-service
ENV AKASH_ADDR=0.0.0.0:7777 AKASH_VESSEL=docker AKASH_DATA=/state/data AKASH_KEYS=/state/keys
ENV AKASH_PROJECTS="[{\"path\":\"/project\",\"bridge\":\"/bridge\"}]"
USER 65532:65532

FROM test-service AS smoke
COPY --from=tests /service-test /service-test
ENTRYPOINT ["/service-test", "--ignored", "--exact", "live::isolated::real_pty_through_the_service"]

# The lab page is deliberately absent from the normal build context. Override
# this empty stage with --build-context live-page=crates/akashd/lab/live.
FROM scratch AS live-page
FROM tests AS lab-build
COPY --from=live-page /index.html /screen.js /lab/
RUN --mount=type=cache,id=akash-cargo,target=/cargo \
    --mount=type=cache,id=akash-live-tests,target=/src/target,sharing=locked \
    set -eu; target="$(uname -m)-unknown-linux-musl"; \
    find crates /lab -type f -exec touch {} +; \
    CARGO_PROFILE_DEV_DEBUG=0 AKASH_EMBED_SURFACE=/lab cargo build --locked --target "$target" -p akashd; \
    install "target/$target/debug/akashd" /lab-service

FROM test-service AS lab
COPY --from=lab-build /lab-service /akashd
ENTRYPOINT ["/akashd"]

FROM debian:trixie-slim@sha256:110eb7328fd5fe79e6ffe98b9049db1d444f645f6978f5b3575aefdf998d4dea AS worker
RUN apt-get update -q \
 && apt-get install -yq --no-install-recommends \
      bash ca-certificates curl file g++ gcc git htop jq less libc6-dev libssl-dev make \
      openssh-client pkg-config procps python3 python3-venv ripgrep unzip vim xz-utils \
 && rm -rf /var/lib/apt/lists/* \
 && git config --system --add safe.directory /work
# Debian 13 stays with Node 20, which gets no more updates from Node itself. The root is
# read-only, so npm install -g goes to the home folder.
RUN set -eu; \
    case "$(uname -m)" in \
        x86_64) arch=x64 sum=1866b4e5a0116e006cdffd40c32980429760613406df18fa5e8900efd0a662cd ;; \
        aarch64) arch=arm64 sum=445cbe20f8dd106dabd470c81bcb0f7758684dac81dc2b68dffcb8af6de927b5 ;; \
        *) echo "There is no Node for $(uname -m)." >&2; exit 1 ;; \
    esac; \
    curl -fsSL "https://nodejs.org/dist/v26.15.1/node-v26.15.1-linux-$arch.tar.gz" -o /tmp/node.tgz; \
    echo "$sum  /tmp/node.tgz" | sha256sum -c -; \
    tar -xzf /tmp/node.tgz -C /usr/local --strip-components=1 --no-same-owner; \
    rm /tmp/node.tgz; \
    mkdir -p /usr/local/etc; \
    echo 'prefix=${HOME}/.local' >/usr/local/etc/npmrc; \
    node --version; npm --version
COPY crates/akash-live/limits.bash /etc/limits.bash
RUN echo '. /etc/limits.bash' >>/etc/bash.bashrc
ARG WORKSPACE_UID=65531
ARG WORKSPACE_GID=65532
RUN set -eu; \
    for id in "$WORKSPACE_UID" "$WORKSPACE_GID"; do \
        case "$id" in ''|0*|*[!0-9]*) echo 'Use a non-root workspace user and group.' >&2; exit 1 ;; esac; \
        test "$id" -lt 4294967295; \
    done; \
    getent group "$WORKSPACE_GID" >/dev/null || groupadd --gid "$WORKSPACE_GID" workspace; \
    useradd --uid "$WORKSPACE_UID" --gid "$WORKSPACE_GID" --home-dir /home/workspace \
        --no-create-home --no-log-init --shell /bin/bash workspace; \
    install -d -o "$WORKSPACE_UID" -g "$WORKSPACE_GID" -m 0700 /home/workspace; \
    install -d -o "$WORKSPACE_UID" -g "$WORKSPACE_GID" -m 0770 /work; \
    install -d -o "$WORKSPACE_UID" -g "$WORKSPACE_GID" -m 0750 /bridge
COPY --from=build /out/akash-pty /akash-pty
WORKDIR /work
ENV AKASH_WORKER_UID=${WORKSPACE_UID} AKASH_WORKSPACE_GID=${WORKSPACE_GID}
USER ${WORKSPACE_UID}:${WORKSPACE_GID}
STOPSIGNAL SIGKILL
ENTRYPOINT ["/akash-pty"]
