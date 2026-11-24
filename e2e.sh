#!/bin/bash
# Runs inside the buccanet-linux:dev container: a fresh desktop session (D-Bus, GNOME Keyring,
# virtual display), the app, and a person at the keyboard. Joins the room in $INVITE, waits for
# the history share, then replies. Screenshots go to /out.
set -euo pipefail
export DISPLAY=:99 BUCCANET_RELAY=${BUCCANET_RELAY:?} GTK_A11Y=none
eval "$(dbus-launch --sh-syntax)"
gnome-keyring-daemon --start --components=secrets > /dev/null
Xvfb :99 -screen 0 1280x800x24 > /dev/null 2>&1 &
sleep 2
buccanet-linux > /tmp/app.log 2>&1 &
sleep 6
# A fresh session has no keyring yet: GNOME Keyring asks for a password once, as on a new desktop.
xdotool type --delay 30 "buccanet-test"
xdotool key Tab
xdotool type --delay 30 "buccanet-test"
xdotool key Return
sleep 4
import -window root /out/linux-onboarding.png
xdotool type --delay 40 "Linux Desktop"
xdotool key Return
sleep 6
xdotool key ctrl+j
sleep 2
xdotool type --delay 10 "$INVITE"
import -window root /out/linux-join-dialog.png
xdotool key Return
sleep 20
import -window root /out/linux-joined.png
xdotool type --delay 40 "Linux read your history"
xdotool key Return
sleep 5
import -window root /out/linux-sent.png
cat /tmp/app.log
