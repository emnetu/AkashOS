# Use the finished Linux/amd64 image, including its embedded Wasm. No Cargo build here.
ARG AKASH_IMAGE=akashos:latest
FROM ${AKASH_IMAGE} AS product

FROM debian:trixie-slim@sha256:110eb7328fd5fe79e6ffe98b9049db1d444f645f6978f5b3575aefdf998d4dea AS build
COPY --from=product /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
COPY snapshot.sources /etc/apt/sources.list.d/debian.sources
RUN echo 'Acquire::https::CAInfo "/etc/ssl/certs/ca-certificates.crt";' >/etc/apt/apt.conf.d/90akash \
 && apt-get update -q --error-on=any \
 && apt-get install -yq --no-install-recommends cpio e2fsprogs git kmod qemu-utils squashfs-tools xz-utils

WORKDIR /work
COPY packages .
RUN sh packages
COPY guest guest/
COPY pack .
RUN --mount=type=bind,from=product,target=/product \
    sh pack /work/root /work/kernel /product /out

FROM scratch
COPY --from=build /out/ /
COPY README.md qemu.args start.ps1 /
COPY --chmod=755 start /start
