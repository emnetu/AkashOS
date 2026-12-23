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
COPY --from=copilot --chown=0:0 /out /
COPY --from=service /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
COPY --from=service --chown=65532:65532 /out/data /data
COPY --from=service --chown=65532:65532 /out/keys /keys
COPY --from=service /out/akashd /akashd
ENV AKASH_ADDR=0.0.0.0:7777 AKASH_DATA=/data AKASH_KEYS=/keys AKASH_VESSEL=docker
# The start commands put a small folder in memory here. Copilot runs in it, so a sign-in
# never touches the disk before it has been sealed.
ENV AKASH_SCRATCH=/run/akash HOME=/run/akash PATH=/usr/bin COPILOT_CLI_DIST_DIR=/usr/lib/copilot
USER 65532:65532
VOLUME ["/data", "/keys"]
EXPOSE 7777
ENTRYPOINT ["/akashd"]
