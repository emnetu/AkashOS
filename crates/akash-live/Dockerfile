# Optional, separate image. Build with the repository root as context.
FROM rust:1.100.1-slim-trixie AS build
ENV RUSTUP_TOOLCHAIN=1.100.1 CARGO_BUILD_JOBS=3 CC_aarch64_unknown_linux_musl=musl-gcc
RUN apt-get update -q \
 && apt-get install -yq --no-install-recommends musl-tools busybox-static \
 && rustup target add "$(uname -m)-unknown-linux-musl"
WORKDIR /src
COPY . .
RUN set -eu; target="$(uname -m)-unknown-linux-musl"; \
    cargo build --locked --release --target "$target" -p akash-kernel --features pty-worker --bin akash-pty; \
    install -D "target/$target/release/akash-pty" /image/akash-pty; \
    install -d -m 2750 -o 0 -g 65532 /image/bridge; \
    mkdir -p /image/project /image/jail/bin /image/jail/tmp /image/jail/work /image/jail/dev; \
    touch /image/jail/dev/null /image/jail/dev/tty; \
    install -m 755 /usr/bin/busybox /image/jail/bin/busybox; \
    for name in sh cat clear cp cut date echo env grep head id ls mkdir mv printf pwd rm sed sleep sort stty tail touch uname vi wc; do \
      ln -s busybox "/image/jail/bin/$name"; \
    done

# Exercise the real HTTP router, bridge and PTY. No test code in either product.
FROM build AS tests
ENV CARGO_PROFILE_TEST_DEBUG=0
RUN set -eu; target="$(uname -m)-unknown-linux-musl"; \
    cargo test --locked --target "$target" -p akashd --test service --no-run; \
    find "target/$target/debug" -type f -name 'service-*' -executable -exec install '{}' /service-test ';'; \
    test -x /service-test

FROM scratch AS smoke
COPY --from=tests /service-test /service-test
ENV AKASH_ADDR=127.0.0.1:7777 AKASH_DATA=/state/data AKASH_KEYS=/state/keys
ENV AKASH_PROJECTS="[{\"path\":\"/project\",\"bridge\":\"/bridge\"}]"
USER 65532:65532
ENTRYPOINT ["/service-test", "--ignored", "--exact", "live::isolated::real_pty_through_the_service"]

FROM scratch AS worker
COPY --from=build /image/ /
USER 0:65532
ENTRYPOINT ["/akash-pty"]
