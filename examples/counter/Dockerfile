# syntax=docker/dockerfile:1
#
# Counter example image: one static musl binary + the built web app, nothing else. An app copies this file.
#
# Build the inputs first:
#   cargo build --release --target aarch64-unknown-linux-musl -p counter-server   # or x86_64-unknown-linux-musl
#   (cd examples/counter/web && npm run wasm && npm run build)                      # produces web/dist
# Single arch, local (from the repository root):
#   docker build -f examples/counter/Dockerfile --build-arg BIN=.target/aarch64-unknown-linux-musl/release/counter-server \
#     -t counter-server .
# Run:  docker run -p 3160:3160 -v counter-data:/data -e COUNTER_BOOTSTRAP_TOKEN=<32+ chars> counter-server

# `scratch` has no shell: prepare the writable data directory (owned by the runtime uid) in a throwaway stage.
FROM --platform=$BUILDPLATFORM busybox:stable AS prep
RUN mkdir -p /data /data/backups && chown -R 10001:10001 /data

FROM scratch
ARG TARGETARCH
ARG BIN=dist-bin/${TARGETARCH}/counter-server
ARG WEB=examples/counter/web/dist
ARG VERSION=dev
ARG REVISION=unknown
LABEL org.opencontainers.image.title="Counter" \
      org.opencontainers.image.description="Counter example server of expressive-kit: REST, OpenAPI, MCP, sync, static web" \
      org.opencontainers.image.source="https://github.com/lenadotgarden/expressive-kit" \
      org.opencontainers.image.licenses="Apache-2.0 OR MIT" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${REVISION}"
COPY --chmod=0555 ${BIN} /counter-server
COPY ${WEB} /web
COPY --from=prep --chown=10001:10001 /data /data

ENV COUNTER_LISTEN=0.0.0.0:3160 \
    COUNTER_DATA_DIR=/data \
    COUNTER_WEB_DIR=/web \
    COUNTER_BACKUP_DIR=/data/backups \
    COUNTER_TIMEZONE=Europe/Paris

# Non-root numeric uid/gid: no passwd file exists in scratch.
USER 10001:10001
VOLUME ["/data"]
EXPOSE 3160

# No curl in scratch: the binary probes its own /healthz.
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 CMD ["/counter-server", "healthcheck"]

ENTRYPOINT ["/counter-server"]
CMD ["serve"]
