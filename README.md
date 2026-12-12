# Buccanet for Linux

The Buccanet desktop app for Linux, in GTK 4 and libadwaita. It links the Rust SDK from `vendor/buccanet` directly and keeps the device keys in the Secret Service.

## Use

1. Rooms: `Ctrl+N` makes one, `Ctrl+J` joins from an invite link, and People lets waiting members in.
2. Contacts (`Ctrl+K`): add someone from People in a room or from a contact link, copy your own link (`Alt+C` in the dialog), and message a contact in a direct chat.
3. Invitations from people outside your contacts wait above the rooms; `Ctrl+I` moves to the first one.
4. Devices (`Ctrl+D`): copy a link for a new device (`Alt+L` in the dialog), or paste one to make this computer a device of your person. Both screens show a code, and the first device lets the new one in once the codes match.
5. Messages: right click, long press or the button beside a bubble opens its actions; `Ctrl+F` searches the open room; a right click on a room opens its menu.
6. Attachments: the clip button, files dropped on the conversation, or photos pasted into the field; hold the microphone to record a voice message, slide up to lock it.

## Where things are kept

The device keys live in the Secret Service. Attachments live in `~/.local/share/buccanet/media`, wallpapers chosen from pictures in `~/.local/share/buccanet/wallpapers`, and each room's wallpaper and bubble colour in `~/.config/buccanet/looks.json`. The passcode of locked rooms is kept as a salted Argon2 hash in `~/.config/buccanet/passcode`.

## Build

Needs the GTK 4 (4.18 or later), libadwaita (1.7 or later) and GStreamer (1.24 or later) development packages, and gettext for the translations. Voice messages and videos need GStreamer's base, good, bad, ugly and libav plugins at run time, with the GTK media backend for GStreamer.

```
git submodule update --init
uv run vendor/buccanet/design/logo/build-icons.py linux .
cargo build --release
```

The stylesheet (`data/style.css`, which holds the design tokens) and the symbolic icons in `data/symbolic` are compiled into the binary. The app reads its translations from `/usr/share/locale`, or from the folder `BUCCANET_LOCALE_DIR` named at build time:

```
for po in po/*.po; do
  lang=$(basename "$po" .po)
  mkdir -p "/usr/share/locale/$lang/LC_MESSAGES"
  msgfmt -o "/usr/share/locale/$lang/LC_MESSAGES/buccanet-linux.mo" "$po"
done
```

## Translations

English is written in the code; `po/fr.po` holds French. After changing a string, refresh the template and merge it into each language:

```
xgettext --language=Rust --from-code=UTF-8 --add-comments=Translators --keyword=tr --keyword=tr_f --keyword=ntr_f:1,2 \
  --package-name=buccanet-linux -o po/buccanet-linux.pot src/*.rs src/ui/*.rs src/ui/*/*.rs src/ui/*/*/*.rs
msgmerge --update po/fr.po po/buccanet-linux.pot
```

## Timings

Set `BUCCANET_TIMINGS=1` to write how long the message menu, an optimistic message and opening a conversation take to standard error, to check them against the budgets in `docs/quality/SPECS.md` of the core (293).

## Test in Docker

The app speaks protocol v2 (`/api/v2`), so it needs a relay built on the same core. The image runs the app under a virtual display. `e2e.sh` onboards, joins the room in `$INVITE`, waits for the history share, replies and waits for a live answer, saving screenshots to `/out`. `$INVITE` is the whole invite link with its `#` fragment, which carries the room admins' request keys, so quote it:

```
docker build -t buccanet-linux:dev .
docker run --rm -e BUCCANET_RELAY=http://host.docker.internal:8758 -e 'INVITE=<link>' -v $PWD/.tmp/out:/out buccanet-linux:dev buccanet-linux-e2e
```

The other side of the room is the `bucca` CLI on the host, as its admin:

```
export BUCCANET_HOME=$PWD/.tmp/bucca-home BUCCANET_RELAY=http://127.0.0.1:8758
bucca init admin --name "CLI Admin" --kind human
room=$(bucca create -p admin --title "Cross platform")
bucca send -p admin $room "History from the CLI"
bucca invite -p admin $room
```

Start the container with the printed link. While the app waits for the history share, `bucca requests -p admin $room` lists its join request and `bucca approve -p admin $room <request id>` lets it in. Once `bucca read -p admin $room` shows the app's reply, a `bucca send` within 20 seconds shows in `linux-live.png`.

## License

AGPL 3.0 (`LICENSE`). Copyright 2026 Ilan Ohayon.
