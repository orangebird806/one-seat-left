FROM node:24-bookworm-slim AS frontend
RUN apt-get update && apt-get install -y --no-install-recommends python3 ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /build/web
COPY web/package*.json ./
RUN npm ci
COPY tools/resources.py tools/prepare.mjs /build/tools/
COPY resources.lock.json LICENSE /build/
COPY models/ /build/models/
COPY web/ ./
RUN npm run build

FROM rust:1.94-bookworm AS backend
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY --from=frontend /build/models ./models
RUN cargo build --release --locked --workspace

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 magician && mkdir -p /app/data && chown magician /app/data
WORKDIR /app
COPY LICENSE ./LICENSE
COPY --from=backend /build/target/release/magician-server /usr/local/bin/magician-server
COPY --from=backend /build/target/release/magician-simulator /usr/local/bin/magician-simulator
COPY --from=backend /build/target/release/magician-ai /usr/local/bin/magician-ai
COPY --from=frontend /build/web/dist ./web/dist
ENV BIND_ADDR=0.0.0.0:3000 DATA_DIR=/app/data
USER magician
EXPOSE 3000
CMD ["magician-server"]
