FROM --platform=$BUILDPLATFORM oven/bun:1.4.2 AS deps
WORKDIR /build/frontend

COPY frontend/package.json frontend/bun.lock frontend/bunfig.toml ./
RUN bun install --frozen-lockfile

FROM --platform=$BUILDPLATFORM rust:1.99.1-bookworm AS engine-tools
WORKDIR /build/engine

COPY engine/Cargo.toml engine/Cargo.lock engine/rust-toolchain.toml ./
COPY vendor/ /build/vendor/
COPY engine/src/ ./src/
COPY engine/scene/ ./scene/
COPY engine/preparation/ ./preparation/
COPY engine/asset-pipeline/ ./asset-pipeline/
RUN cargo build --locked --release -p openmars-engine-assets

FROM deps AS assets
COPY frontend/scripts/assets/ ./scripts/assets/
COPY assets/ /build/assets/
COPY engine/asset-pipeline/ /build/engine/asset-pipeline/
COPY engine/Cargo.lock /build/engine/Cargo.lock
COPY engine/Cargo.toml engine/rust-toolchain.toml /build/engine/
COPY --from=engine-tools /build/engine/target/release/openmars-engine-assets /usr/local/bin/openmars-engine-assets
ENV OPENMARS_ASSET_TOOL=/usr/local/bin/openmars-engine-assets
RUN bun run assets

FROM engine-tools AS engine
RUN cargo install --locked --version 0.2.129 wasm-bindgen-cli && \
    for backend in webgpu webgl2; do \
      cargo build --locked --release --target wasm32-unknown-unknown --target-dir "target/$backend" --no-default-features --features "$backend" && \
      wasm-bindgen --target web --remove-name-section --out-dir "pkg/$backend" --out-name openmars_engine "target/$backend/wasm32-unknown-unknown/release/openmars_engine.wasm" || exit 1; \
    done && \
    cargo build --locked --release -p openmars-terrain-worker --target wasm32-unknown-unknown --target-dir target/preparation && \
    wasm-bindgen --target web --remove-name-section --out-dir pkg/preparation --out-name terrain_worker target/preparation/wasm32-unknown-unknown/release/openmars_terrain_worker.wasm

FROM deps AS web
ARG BUILD_VERSION="localbuild"
ENV VITE_APP_VERSION=${BUILD_VERSION}

COPY frontend/ ./
COPY --from=engine /build/engine/pkg/ /build/engine/pkg/
COPY --from=assets /build/frontend/public/ ./public/
COPY --from=assets /build/frontend/src/assets/generated/ ./src/assets/generated/
RUN bun run --bun vite build && \
    find build -type f \( -name '*.js' -o -name '*.css' -o -name '*.html' -o -name '*.json' \
        -o -name '*.svg' -o -name '*.map' -o -name '*.wasm' \) -exec gzip -k -9 {} +

FROM nginx:alpine
WORKDIR /app

COPY --from=web /build/frontend/build /usr/share/nginx/html
COPY frontend/nginx.conf /etc/nginx/conf.d/default.conf

RUN addgroup -g 1000 appuser && \
    adduser -D -u 1000 -G appuser appuser && \
    chown -R appuser:appuser /usr/share/nginx/html /var/cache/nginx /var/log/nginx /etc/nginx/conf.d && \
    touch /var/run/nginx.pid && \
    chown appuser:appuser /var/run/nginx.pid

USER appuser

EXPOSE 3000

HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD wget --quiet --tries=1 --output-document=/dev/null http://127.0.0.1:3000/health || exit 1

CMD ["nginx", "-g", "daemon off;"]
