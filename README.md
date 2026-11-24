# Buccanet for Linux

The Buccanet desktop app for Linux, in GTK 4 and libadwaita. It links the Rust SDK from `vendor/buccanet` directly and keeps the device keys in the Secret Service.

## Build

Needs the GTK 4 and libadwaita development packages.

```
git submodule update --init
uv run vendor/buccanet/design/logo/build-icons.py linux .
cargo build --release
```

## Test in Docker

The image runs the app under a virtual display. `e2e.sh` onboards, joins the room in `$INVITE`, waits for the history share and replies, saving screenshots to `/out`:

```
docker build -t buccanet-linux:dev .
docker run --rm -e BUCCANET_RELAY=http://host.docker.internal:8758 -e INVITE=<link> -v $PWD/.tmp/out:/out buccanet-linux:dev buccanet-linux-e2e
```

## License

AGPL 3.0 (`LICENSE`). Copyright 2026 Ilan Ohayon.
