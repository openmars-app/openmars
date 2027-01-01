FROM --platform=$BUILDPLATFORM golang:1.27.2-alpine AS server
WORKDIR /build

RUN apk add --no-cache git ca-certificates tzdata

COPY backend/go.mod backend/go.sum ./
RUN go mod download

COPY backend/ .

ARG BUILD_VERSION="localbuild"
ARG TARGETOS
ARG TARGETARCH
RUN CGO_ENABLED=0 GOOS=$TARGETOS GOARCH=$TARGETARCH go build \
    -ldflags="-w -s -X main.Version=${BUILD_VERSION}" \
    -o server \
    cmd/server/main.go

FROM alpine:latest
WORKDIR /app

RUN apk --no-cache add ca-certificates tzdata bash curl libstdc++ libgcc && \
    addgroup -g 1000 appuser && \
    adduser -D -u 1000 -G appuser appuser

RUN curl -fsSL https://claude.ai/install.sh | bash && \
    chmod 755 /root && \
    ln -s /root/.local/bin/claude /usr/local/bin/claude

COPY --from=server /build/server .
COPY --from=server /build/assets ./assets
COPY changelog/ ./changelog

# Source code for Claude bug report analysis.
COPY backend/internal/ /repo/backend/internal/
COPY backend/cmd/ /repo/backend/cmd/
COPY backend/assets/ /repo/backend/assets/
COPY frontend/src/ /repo/frontend/src/

ENV OPENMARS_REPO_PATH=/repo
ENV OPENMARS_WEB_DIR=/no-web
ENV SHELL=/bin/bash

RUN chown -R appuser:appuser /app /repo
USER appuser

EXPOSE 3001

HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD wget --quiet --tries=1 --output-document=/dev/null http://localhost:3001/api/v1/health || exit 1

CMD ["./server"]
