# AkashOS, built entirely from source. `./akash` or `akash.cmd` runs this for you.

FROM rust:1.100.1-slim-trixie@sha256:bdf548b9314415469f081d13981d641e7720fb716ca288af2006993cdf8fd819 AS base
# The image already holds this toolchain. Without this, rust-toolchain.toml would
# make rustup download a second one.
ENV RUSTUP_TOOLCHAIN=1.100.1
RUN apt-get update -q \
 && apt-get install -yq --no-install-recommends curl musl-tools \
 && rm -rf /var/lib/apt/lists/* \
 && rustup target add wasm32-unknown-unknown "$(uname -m)-unknown-linux-musl"

FROM base AS copilot
# GitHub's own program, which the Copilot connection talks to. It normally unpacks 400 MB
# of itself into its home folder first. Here that folder is small, in memory and new for
# every request, so the image holds it unpacked and COPILOT_CLI_DIST_DIR says where.
# Its licence only allows unmodified copies, so all of it is here.
RUN set -eu; \
    case "$(uname -m)" in \
      x86_64)  arch=x64   sum=b505a3226876543e5f24a20fe00916b80ece8d349a78e7ab6d37dcb368bddf87 ;; \
      aarch64) arch=arm64 sum=cf54443fc1a324fa72eb1a5a94f22f622252b54bf43af7c9d8e892f155ea6701 ;; \
      *) echo "AkashOS builds on x86-64 and arm64 computers." >&2; exit 1 ;; \
    esac; \
    curl -fsSL "https://github.com/github/copilot-cli/releases/download/v1.0.129/copilot-linux-$arch.tar.gz" -o /tmp/copilot.tgz; \
    echo "$sum  /tmp/copilot.tgz" | sha256sum -c -; \
    mkdir -p /out/usr/bin /out/usr/lib; \
    tar -xzf /tmp/copilot.tgz -C /out/usr/bin; \
    HOME=/tmp/home COPILOT_CACHE_HOME=/tmp/unpacked /out/usr/bin/copilot --no-auto-update --version; \
    mv "/tmp/unpacked/pkg/linux-$arch/1.0.129" /out/usr/lib/copilot; \
    ldd /out/usr/bin/copilot /out/usr/lib/copilot/prebuilds/*/*.node \
      | grep -o '/lib[^ ]*\.so[^ ]*' | sort -u | xargs cp --dereference --parents -t /out; \
    rm -rf /tmp/copilot.tgz /tmp/home /tmp/unpacked

FROM base AS tools
# wasm-bindgen has to be the version in Cargo.lock, wasm-opt the one Trunk was made for.
# Trunk finds them here, and --offline below stops the build if a version doesn't fit.
RUN set -eu; \
    machine="$(uname -m)"; \
    case "$machine" in \
      x86_64)  trunk=8c2ace46d7aac385096fee7e6905047a6b449b7917031f2b91e9a1caf437b827 \
               bindgen=9687f3bb551b9f66f37ed32a40d7913a00f7962db653054e56857bc306c3227f \
               opt=b5bf1f0eaf17c63ee588ff7a5954dc8f6ce2c26989051c66f24dfe9ece3e46db ;; \
      aarch64) trunk=019e6cf750622bdf6c3e56da1d0913ac63cf0a303a532aa46ad9d61c1b9252a0 \
               bindgen=99ffc93ce80081b91632e2b539b782821a8f3439ab0fddc645287462b2f55d3d \
               opt=ba991f677edd9a21d2bc96c0144bc8ac5b112d4d98a3eb266e075e22e557df2a ;; \
      *) echo "AkashOS builds on x86-64 and arm64 computers." >&2; exit 1 ;; \
    esac; \
    install_from() { \
      curl -fsSL "https://github.com/$1" -o /tmp/tool.tgz; \
      echo "$2  /tmp/tool.tgz" | sha256sum -c -; \
      tar -xzf /tmp/tool.tgz -C /usr/local/bin --transform='s|.*/||' "$3"; \
      rm /tmp/tool.tgz; \
    }; \
    install_from "trunk-rs/trunk/releases/download/v0.22.3/trunk-$machine-unknown-linux-musl.tar.gz" \
      "$trunk" trunk; \
    install_from "wasm-bindgen/wasm-bindgen/releases/download/0.2.130/wasm-bindgen-0.2.130-$machine-unknown-linux-musl.tar.gz" \
      "$bindgen" "wasm-bindgen-0.2.130-$machine-unknown-linux-musl/wasm-bindgen"; \
    install_from "WebAssembly/binaryen/releases/download/version_131/binaryen-version_131-$machine-linux.tar.gz" \
      "$opt" binaryen-version_131/bin/wasm-opt
# Together the two builds need more than 4 GB of memory, which is about what Docker gets
# on a Mac with 8. Where memory and swap come to less than 6 GB, they take turns.
RUN printf '%s\n' '#!/bin/sh' \
      "awk '/^(Mem|Swap)Total/ { kb += \$2 } END { exit kb < 6e6 }' /proc/meminfo \\" \
      '  || exec flock /cargo/turn "$@"' \
      'exec "$@"' > /usr/local/bin/in-turn \
 && chmod +x /usr/local/bin/in-turn
# The next two stages run at the same time and share their downloads. Cargo keeps its
# lock in this folder, so all of it is shared: with only the registry they collide.
ENV CARGO_HOME=/cargo
WORKDIR /src
COPY . .
# Earlier build output is kept, and cargo compares file times to decide what to reuse.
# A file saved while the last build was running would look old, so everything is new.
RUN find . -type f -exec touch {} +

FROM tools AS surface
# In one piece this program keeps a single processor busy for several minutes. In sixteen
# parts, and without optimising across crates, it is also smaller.
ENV CARGO_PROFILE_SURFACE_LTO=off CARGO_PROFILE_SURFACE_CODEGEN_UNITS=16
RUN --mount=type=cache,id=akash-cargo,target=/cargo \
    --mount=type=cache,id=akash-surface,target=/src/target \
    set -eu; \
    cargo fetch --locked --target wasm32-unknown-unknown --target "$(uname -m)-unknown-linux-gnu"; \
    cd crates/akash-surface; \
    in-turn trunk build --release --locked --offline --dist /out/surface

FROM tools AS service
# Optimising across crates made the program no faster and slightly larger, and every
# rebuild six times slower. Sixteen parts per crate cut the first build by a third.
ENV CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
# On arm64, Apple's included, the build looks for a C compiler that Debian names this.
ENV CC_aarch64_unknown_linux_musl=musl-gcc
# All but the last step, while the surface is being built.
RUN --mount=type=cache,id=akash-cargo,target=/cargo \
    --mount=type=cache,id=akash-service,target=/src/target \
    in-turn cargo build --release --locked -p akashd --lib --target "$(uname -m)-unknown-linux-musl"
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
COPY --from=copilot --chown=0:0 /out /
COPY --from=service /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
COPY --from=service --chown=65532:65532 /out/data /data
COPY --from=service --chown=65532:65532 /out/keys /keys
COPY --from=service /out/akashd /akashd
ENV AKASH_ADDR=0.0.0.0:7777 AKASH_DATA=/data AKASH_KEYS=/keys AKASH_VESSEL=docker
# The start commands put a small folder in memory here. Copilot runs in it, so a sign-in
# is saved only once it has been sealed.
ENV AKASH_SCRATCH=/run/akash HOME=/run/akash PATH=/usr/bin COPILOT_CLI_DIST_DIR=/usr/lib/copilot
USER 65532:65532
VOLUME ["/data", "/keys"]
EXPOSE 7777
ENTRYPOINT ["/akashd"]
