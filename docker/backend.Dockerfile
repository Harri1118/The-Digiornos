# syntax=docker/dockerfile:1
# Local Docker build of backend/ (docker-compose.yml). Railway builds the backend with Railpack from
# backend/railway.json, not with this file (it lives outside the service dir on purpose: a Dockerfile in a
# service's root would make Railway switch to a Docker build).
FROM rust:1.96.0-slim-bookworm AS build
# Use the image's toolchain (the version rust-toolchain.toml pins) without fetching its rustfmt/clippy.
ENV RUSTUP_TOOLCHAIN=1.96.0
WORKDIR /src
COPY backend/ .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked && cp target/release/backend /usr/local/bin/backend

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /usr/local/bin/backend /usr/local/bin/backend
WORKDIR /app
ENV PORT=8080 PARCEL_DB_PATH=/data/parcels.sqlite
EXPOSE 8080
CMD ["backend"]
