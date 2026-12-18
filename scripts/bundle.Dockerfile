# Cargo normalizes timestamps in source archives. A shared target directory
# can silently reuse an old executable from another build of the same version.
# Cache registry downloads only. Each changed source layer compiles from scratch.
FROM rust:1.94.1-slim-bookworm AS build
ARG TOOL
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    cargo install --locked --jobs 2 --path . --target-dir /src/target --root /installed && \
    test -x "/installed/bin/$TOOL"

FROM debian:bookworm-slim AS test
ARG TOOL
COPY --from=build /installed/bin/ /checked/bin/
USER 65532:65532
RUN --network=none "/checked/bin/$TOOL" --version

FROM scratch
COPY --from=test /checked/ /
