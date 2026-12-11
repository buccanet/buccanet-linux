# Builds the Linux app, then a small image that runs it under a virtual display for tests.
FROM rust:1.94-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends libgtk-4-dev libadwaita-1-dev gettext python3 python3-pil \
    libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
COPY data ./data
COPY po ./po
COPY vendor/buccanet ./vendor/buccanet
RUN python3 vendor/buccanet/design/logo/build-icons.py linux . \
 && cargo build --release \
 && cp target/release/buccanet-linux /usr/local/bin/buccanet-linux \
 && rm -rf target /usr/local/cargo/registry
# The translation catalogues, compiled where the app looks for them.
RUN for po in po/*.po; do \
      lang=$(basename "$po" .po); \
      mkdir -p "/locale/$lang/LC_MESSAGES"; \
      msgfmt --check -o "/locale/$lang/LC_MESSAGES/buccanet-linux.mo" "$po"; \
    done

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
    libgtk-4-1 libadwaita-1-0 adwaita-icon-theme librsvg2-common fonts-cantarell fonts-noto-color-emoji locales \
    libgtk-4-media-gstreamer gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
    gstreamer1.0-plugins-ugly gstreamer1.0-libav gstreamer1.0-pulseaudio \
    xvfb xdotool xclip imagemagick socat gnome-keyring libsecret-tools dbus-x11 ca-certificates fonts-dejavu-core \
    && rm -rf /var/lib/apt/lists/* \
    && sed -i -E 's/^# (en_US|fr_FR)\.UTF-8/\1.UTF-8/' /etc/locale.gen && locale-gen
COPY --from=build /usr/local/bin/buccanet-linux /usr/local/bin/buccanet-linux
COPY --from=build /src/data/icons /usr/share/icons/hicolor
COPY --from=build /locale /usr/share/locale
COPY data/chat.buccanet.Buccanet.desktop /usr/share/applications/
COPY e2e.sh /usr/local/bin/buccanet-linux-e2e
ENV LANG=en_US.UTF-8
CMD ["buccanet-linux"]
