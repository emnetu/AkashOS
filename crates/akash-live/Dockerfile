# Optional, separate image. Build with the repository root as context.
FROM rust:1.100.1-slim-trixie@sha256:bdf548b9314415469f081d13981d641e7720fb716ca288af2006993cdf8fd819 AS build
ENV RUSTUP_TOOLCHAIN=1.100.1 CARGO_BUILD_JOBS=3 CC_aarch64_unknown_linux_musl=musl-gcc
RUN apt-get update -q \
 && apt-get install -yq --no-install-recommends musl-tools \
 && rustup target add "$(uname -m)-unknown-linux-musl"
WORKDIR /src
COPY . .
RUN set -eu; target="$(uname -m)-unknown-linux-musl"; \
    cargo build --locked --release --target "$target" -p akash-kernel --features pty-worker --bin akash-pty; \
    install -D "target/$target/release/akash-pty" /out/akash-pty

# Exercise the real HTTP router, bridge and PTY. No test code in either product.
FROM build AS tests
ENV CARGO_PROFILE_TEST_DEBUG=0
RUN set -eu; target="$(uname -m)-unknown-linux-musl"; \
    cargo test --locked --target "$target" -p akash-kernel --features pty-worker \
        --lib --bin akash-pty -- pty::tests sandbox::tests; \
    cargo test --locked --target "$target" -p akashd --test service --no-run; \
    find "target/$target/debug" -type f -name 'service-*' -executable -exec install '{}' /service-test ';'; \
    test -x /service-test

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
RUN set -eu; target="$(uname -m)-unknown-linux-musl"; \
    CARGO_PROFILE_DEV_DEBUG=0 AKASH_EMBED_SURFACE=/lab cargo build --locked --target "$target" -p akashd; \
    install "target/$target/debug/akashd" /lab-service

FROM test-service AS lab
COPY --from=lab-build /lab-service /akashd
ENTRYPOINT ["/akashd"]

FROM debian:trixie-slim@sha256:110eb7328fd5fe79e6ffe98b9049db1d444f645f6978f5b3575aefdf998d4dea AS worker
RUN apt-get update -q \
 && apt-get install -yq --no-install-recommends \
      bash ca-certificates curl git htop less openssh-client procps python3 vim \
 && rm -rf /var/lib/apt/lists/* \
 && git config --system --add safe.directory /work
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
ENTRYPOINT ["/akash-pty"]
