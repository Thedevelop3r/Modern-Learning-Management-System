# Builds one backend binary into a minimal, non-root image.
#
#   docker build -f infra/docker/backend.Dockerfile --build-arg BIN=lms-api -t mlms/lms-api .

# Pinned to bookworm (Debian 12), not just "slim": the untagged variant now
# resolves to Debian 13 "trixie" (glibc 2.38), while the runtime stage below
# is `distroless/cc-debian12` (bookworm, glibc 2.36) -- a binary built
# against the newer glibc fails to start there with "version `GLIBC_2.38'
# not found". Pinning both stages to the same Debian release keeps them
# compatible.
FROM rust:1.97-slim-bookworm AS build
ARG BIN
WORKDIR /src
COPY backend/ .
# `sharing=locked` on both mounts: this Dockerfile builds six different
# binaries (one `docker compose build` per BIN, run in parallel by
# Compose/BuildKit), all sharing these same two cache-mount paths.
# BuildKit's default `sharing=shared` lets them read/write a mount at the
# same time with no cross-build mutual exclusion. On the registry mount
# that corrupted concurrent crate extraction ("failed to unpack package
# ...: File exists"); on the target mount it corrupts concurrent
# dependency compilation instead -- one build's half-written artifact for
# a shared dependency (e.g. sqlx) gets linked against by another build,
# which then fails with "can't find crate for `sqlx`" even though sqlx
# itself built fine moments earlier in a different build. `locked` makes
# BuildKit serialize access to each mount across the parallel builds,
# trading some of the speed benefit of sharing compiled dependency
# artifacts for actually getting a correct build.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked --bin "${BIN}" \
    && cp "target/release/${BIN}" /service

COPY infra/docker/healthcheck.rs /tmp/healthcheck.rs
RUN rustc -O /tmp/healthcheck.rs -o /healthcheck

FROM debian:bookworm-slim AS workers
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates ffmpeg \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 65532 --no-create-home nonroot
COPY --from=build /service /service
COPY --from=build /healthcheck /healthcheck
USER nonroot
EXPOSE 8080
ENTRYPOINT ["/service"]

FROM gcr.io/distroless/cc-debian12:nonroot AS runtime
COPY --from=build /service /service
COPY --from=build /healthcheck /healthcheck
USER nonroot
EXPOSE 8080
ENTRYPOINT ["/service"]
