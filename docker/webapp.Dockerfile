# syntax=docker/dockerfile:1
# Local Docker build of webapp/ (docker-compose.yml). Railway doesn't use this file.
# `bun run start` bundles the client when it starts, inlining BUN_PUBLIC_BACKEND_URL (bunfig.toml), so the
# backend URL the browser uses is the container's environment (compose sets it).
FROM oven/bun:1-slim
WORKDIR /app
COPY webapp/package.json webapp/bun.lock ./
RUN bun install --frozen-lockfile
COPY webapp/ .
ENV PORT=3000 BUN_PUBLIC_BACKEND_URL=http://localhost:8080
EXPOSE 3000
CMD ["bun", "run", "start"]
