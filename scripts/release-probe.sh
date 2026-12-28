# Drives the optimised build by its on-screen text, as it can't be inspected.
pkg=io.github.abenezerfekadu.hop
pic() { adb exec-out screencap -p > /tmp/s.png; echo "SHOT $1 $(convert /tmp/s.png -resize 320x -quality 55 jpg:- | base64 -w0)"; }
dump() { adb shell uiautomator dump /sdcard/ui.xml >/dev/null 2>&1; adb shell cat /sdcard/ui.xml; }
tap() { for i in $(seq 25); do b=$(dump | grep -oE "text=\"[^\"]*$1[^\"]*\"[^>]*bounds=\"\[[0-9,]+\]\[[0-9,]+\]" | tail -1 | grep -oE '[0-9]+' | tail -4 | xargs); [ -n "$b" ] && { set -- $b; adb shell input tap $((($1+$3)/2)) $((($2+$4)/2)); return 0; }; sleep 2; done; echo "PROBE not found: $1"; return 1; }
adb install -r "$1"; adb shell pm grant $pkg android.permission.CAMERA; adb shell pm grant $pkg android.permission.POST_NOTIFICATIONS
adb shell settings put global hide_error_dialogs 1
adb shell pm disable-user --user 0 com.google.android.gms
sleep 5
adb shell am start -n $pkg/.MainActivity; sleep 30; pic start
tap "Scan a code"; sleep 1; pic scanning; sleep 8; pic scanned
if dump | grep -qE 'text="[^"]*Apps'; then echo "PROBE release build scanned the code"; else echo "PROBE release build did NOT scan"; adb logcat -d | grep -iE "barhopper|mlkit|barcode|AndroidRuntime" | tail -40; exit 1; fi
