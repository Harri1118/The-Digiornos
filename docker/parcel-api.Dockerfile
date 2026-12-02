# syntax=docker/dockerfile:1
# Local Docker build of parcelAPI/ (docker-compose.yml), with the small sample dataset baked in
# (parcelAPI/sample/, made by parcelAPI/scripts/make_sample.ts). Railway doesn't use this file.
FROM oven/bun:1-slim
WORKDIR /app
COPY parcelAPI/package.json parcelAPI/bun.lock ./
RUN bun install --frozen-lockfile --production
COPY parcelAPI/ .
ENV PORT=4000 \
    DB_PATH=/data/locations.sqlite \
    DATA_DIR=/tmp/parcel-data \
    ZIP_LINK=file:///app/sample/locations.zip \
    CSV_RAW_LINK=file:///app/sample/prices.csv
EXPOSE 4000
CMD ["bun", "src/index.ts"]
