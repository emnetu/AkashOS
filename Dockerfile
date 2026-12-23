# AkashOS, built entirely from source. `./akash` or `akash.cmd` runs this for you.

FROM rust:1.100.1-slim-trixie AS tools
# The image already holds this toolchain. Without this, rust-toolchain.toml would
# make rustup download a second one.
ENV RUSTUP_TOOLCHAIN=1.100.1
RUN apt-get update -q \
 && apt-get install -yq --no-install-recommends curl musl-tools \
 && rm -rf /var/lib/apt/lists/* \
 && rustup target add wasm32-unknown-unknown "$(uname -m)-unknown-linux-musl"
RUN set -eu; \
    case "$(uname -m)" in \
      x86_64)  sum=8c2ace46d7aac385096fee7e6905047a6b449b7917031f2b91e9a1caf437b827 ;; \
      aarch64) sum=019e6cf750622bdf6c3e56da1d0913ac63cf0a303a532aa46ad9d61c1b9252a0 ;; \
      *) echo "AkashOS builds on x86-64 and arm64 computers." >&2; exit 1 ;; \
    esac; \
    curl -fsSL "https://github.com/trunk-rs/trunk/releases/download/v0.22.3/trunk-$(uname -m)-unknown-linux-musl.tar.gz" -o /tmp/trunk.tgz; \
    echo "$sum  /tmp/trunk.tgz" | sha256sum -c -; \
    tar -xzf /tmp/trunk.tgz -C /usr/local/bin; \
    rm /tmp/trunk.tgz
# The next two stages run at the same time and share their downloads. Cargo keeps its
# lock in this folder, so all of it is shared: with only the registry they collide.
ENV CARGO_HOME=/cargo
WORKDIR /src
COPY . .
# Earlier build output is kept, and cargo compares file times to decide what to reuse.
# A file saved while the last build was running would look old, so everything is new.
RUN find . -type f -exec touch {} +

FROM tools AS surface
RUN --mount=type=cache,id=akash-cargo,target=/cargo \
    --mount=type=cache,id=akash-trunk,target=/root/.cache/trunk \
    --mount=type=cache,id=akash-surface,target=/src/target \
    cd crates/akash-surface && trunk build --release --locked --dist /out/surface

FROM tools AS service
# Optimising across crates made the program no faster and slightly larger, and every
# rebuild six times slower. Sixteen parts per crate cut the first build by a third.
ENV CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
# On arm64, Apple's included, the build looks for a C compiler that Debian names this.
ENV CC_aarch64_unknown_linux_musl=musl-gcc
# All but the last step, while the surface is being built.
RUN --mount=type=cache,id=akash-cargo,target=/cargo \
    --mount=type=cache,id=akash-service,target=/src/target \
    cargo build --release --locked -p akashd --lib --target "$(uname -m)-unknown-linux-musl"
COPY --from=surface /out/surface /surface
RUN --mount=type=cache,id=akash-cargo,target=/cargo \
    --mount=type=cache,id=akash-service,target=/src/target \
    set -eu; \
    find /surface -type f -exec touch {} +; \
    target="$(uname -m)-unknown-linux-musl"; \
    AKASH_EMBED_SURFACE=/surface cargo build --release --locked -p akashd --target "$target"; \
    mkdir -p /out/data /out/keys; \
    strip -o /out/akashd "target/$target/release/akashd"

FROM scratch
COPY --from=service /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
COPY --from=service --chown=65532:65532 /out/data /data
COPY --from=service --chown=65532:65532 /out/keys /keys
COPY --from=service /out/akashd /akashd
ENV AKASH_ADDR=0.0.0.0:7777 AKASH_DATA=/data AKASH_KEYS=/keys AKASH_VESSEL=docker
USER 65532:65532
VOLUME ["/data", "/keys"]
EXPOSE 7777
ENTRYPOINT ["/akashd"]
