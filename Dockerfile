# syntax=docker/dockerfile:1

# 构建阶段与运行阶段的基础镜像都可覆盖（例如国内镜像源）。
ARG RUST_IMAGE=rust:1-bookworm
ARG RUNTIME_IMAGE=debian:bookworm-slim

FROM ${RUST_IMAGE} AS builder
ARG CARGO_MIRROR=sparse+https://rsproxy.cn/index/

# crates.io 国内镜像（稀疏索引）：默认 rsproxy，可用 --build-arg CARGO_MIRROR=... 覆盖，
# 传空字符串则走官方源（例如在海外构建）。
RUN if [ -n "$CARGO_MIRROR" ]; then \
      mkdir -p "${CARGO_HOME:-/usr/local/cargo}" \
      && printf '[source.crates-io]\nreplace-with = "mirror"\n\n[source.mirror]\nregistry = "%s"\n' "$CARGO_MIRROR" \
         > "${CARGO_HOME:-/usr/local/cargo}/config.toml"; \
    fi

WORKDIR /app

# 依赖层：先编译一个空壳，源码变动时只重编业务 crate，依赖保持缓存
COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src \
    && printf 'fn main() {}\n' > src/main.rs \
    && printf '' > src/lib.rs \
    && cargo build --release --locked \
    && rm -rf src

# 业务层：migrations 必须在编译前就位（sqlx::migrate! 内置迁移）
COPY src ./src
COPY migrations ./migrations
# COPY 会保留源文件的修改时间，可能早于上一步的构建产物，cargo 会误判为“未变化”而跳过编译，
# 因此先 touch，确保业务 crate 一定重新编译。
RUN touch src/main.rs src/lib.rs \
    && cargo build --release --locked \
    && strip target/release/feel

FROM ${RUNTIME_IMAGE} AS runtime
ARG APT_MIRROR=mirrors.tuna.tsinghua.edu.cn

# 把 Debian 官方源替换为国内镜像（deb822 的 debian.sources 与旧式 sources.list 都处理）；
# 传空字符串则使用官方源（例如在海外构建）。
RUN if [ -n "$APT_MIRROR" ]; then \
      for file in /etc/apt/sources.list /etc/apt/sources.list.d/*.sources /etc/apt/sources.list.d/*.list; do \
        if [ -f "$file" ]; then \
          sed -i "s|deb.debian.org|${APT_MIRROR}|g; s|security.debian.org|${APT_MIRROR}|g" "$file"; \
        fi; \
      done; \
    fi \
    && apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home feel

COPY --from=builder /app/target/release/feel /usr/local/bin/feel

USER feel
WORKDIR /home/feel

ENV BIND_ADDR=0.0.0.0:8080 \
    RUST_LOG=info,feel=info

EXPOSE 8080

HEALTHCHECK --interval=10s --timeout=3s --start-period=15s --retries=5 \
    CMD curl -fsS http://127.0.0.1:8080/healthz || exit 1

ENTRYPOINT ["/usr/local/bin/feel"]
