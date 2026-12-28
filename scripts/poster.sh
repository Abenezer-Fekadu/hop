#!/bin/bash
# Puts a Hop code where the Android emulator's camera looks. Run before the
# emulator starts. Needs qrencode and target/release/hop.
set -euo pipefail
room="$ANDROID_HOME/emulator/resources"
code=$( (timeout 8 target/release/hop --data-dir "$(mktemp -d)" receive || true) | grep -oE 'hop1\S+' | head -1)
qrencode -s 12 -m 4 -o "$room/hop.png" "$code"
cat > "$room/Toren1BD.posters" <<END
poster hop
size 1 1
position 0 0 -1.5
rotation 0 0 0
default hop.png
END
