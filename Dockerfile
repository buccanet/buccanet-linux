# Builds the Linux app, then a small image that runs it under a virtual display for tests.
FROM rust:1.94-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends libgtk-4-dev libadwaita-1-dev python3 python3-pil \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY data ./data
COPY vendor/buccanet ./vendor/buccanet
RUN python3 vendor/buccanet/design/logo/build-icons.py linux . \
 && cargo build --release \
 && cp target/release/buccanet-linux /usr/local/bin/buccanet-linux \
 && rm -rf target /usr/local/cargo/registry

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
    libgtk-4-1 libadwaita-1-0 xvfb xdotool xclip imagemagick gnome-keyring libsecret-tools dbus-x11 ca-certificates fonts-dejavu-core \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /usr/local/bin/buccanet-linux /usr/local/bin/buccanet-linux
COPY --from=build /src/data/icons /usr/share/icons/hicolor
COPY data/chat.buccanet.Buccanet.desktop /usr/share/applications/
COPY e2e.sh /usr/local/bin/buccanet-linux-e2e
CMD ["buccanet-linux"]
