FROM rust:1.86-bookworm AS builder
WORKDIR /app
COPY Cargo.toml presets.toml ./
COPY src ./src
COPY crates ./crates
RUN cargo build --release --locked || cargo build --release

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    ffmpeg \
    poppler-utils \
    ghostscript \
    && rm -rf /var/lib/apt/lists/* \
    && useradd -m -u 1000 -s /bin/sh appuser

WORKDIR /app
COPY --from=builder /app/target/release/talha /usr/local/bin/talha
COPY presets.toml /app/presets.toml

RUN mkdir -p /tmp/talha-jobs && chown -R 1000:1000 /app /tmp/talha-jobs
USER 1000:1000

ENV TALHA_CONFIG=/app/presets.toml
ENV TALHA_BIND_ADDR=0.0.0.0:7910
ENV TALHA_WORK_DIR=/tmp/talha-jobs

EXPOSE 7910
HEALTHCHECK --interval=30s --timeout=5s --retries=3 CMD ["sh", "-c", "exec 3<>/dev/tcp/127.0.0.1/7910"]

ENTRYPOINT ["talha", "serve"]
