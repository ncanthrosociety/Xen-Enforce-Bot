# Builds the program in one stage and ships only the binary.
FROM rust:1.100.1-slim AS build
WORKDIR /app

# Dependencies first, so editing the source does not rebuild them.
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
    && cargo build --release --locked \
    && rm -rf src

# Empty for production. The test stack passes `test-hooks`.
ARG FEATURES=""
COPY src ./src
COPY migrations ./migrations
COPY templates ./templates
COPY assets ./assets
COPY languages ./languages
# The copied files keep their old timestamps; touching makes cargo rebuild the real program.
RUN touch src/main.rs && cargo build --release --locked --features "$FEATURES"

FROM debian:trixie-slim
# The system's trusted certificates, to check the CAPTCHA services' certificates.
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --no-create-home xeb
COPY --from=build /app/target/release/xeb /usr/local/bin/xeb
USER xeb
ENTRYPOINT ["xeb"]
CMD ["serve"]
