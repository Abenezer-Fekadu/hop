pkg=io.github.abenezerfekadu.hop
links() { adb shell dumpsys activity providers | grep -E "ContentProviderConnection|-> .*$1|ContentProviderRecord" | grep -B1 -E "\-> .*:$1" | grep -vE "^--" | tr -s ' ' | grep -vE "u0 $1/" ; }
adb shell settings put global hide_error_dialogs 1
adb install -r "$1" >/dev/null; adb logcat -G 16M
adb shell dumpsys package com.google.android.webview | grep versionName | sed 's/^/PROBE webview/'
adb shell am start -n $pkg/.MainActivity
for i in $(seq 12); do sleep 5; echo "PROBE hop at $((i*5)) s: $(links $pkg | grep -A1 gms | tr '\n' ' ')"; done
echo "PROBE pid before $(adb shell pidof $pkg)"
adb shell am force-stop com.google.android.gms; sleep 6
echo "PROBE pid after $(adb shell pidof $pkg)"
adb logcat -d -b all | grep -E "am_kill.*(hop|depends)|Killing.*(hop|depends)" | sed 's/^/PROBE /'
echo "PROBE --- a plain page in another app, for comparison"
adb shell "echo '<p>hello</p>' > /sdcard/Download/a.html"
adb shell am start -n com.android.htmlviewer/.HTMLViewerActivity -a android.intent.action.VIEW -t text/html -d "data:text/html,hello"
for i in 1 2 3 4; do sleep 5; echo "PROBE viewer at $((i*5)) s: $(links com.android.htmlviewer | grep -A1 gms | tr '\n' ' ')"; done
echo "PROBE viewer before $(adb shell pidof com.android.htmlviewer)"; adb shell am force-stop com.google.android.gms; sleep 6; echo "PROBE viewer after $(adb shell pidof com.android.htmlviewer)"
adb logcat -d -b all | grep -E "am_kill.*depends|Killing.*depends" | sed 's/^/PROBE /'
adb logcat -d | grep -iE "font" | grep -viE "chimera|PackageParser" | head -40 | sed 's/^/PROBE /' | cut -c1-240
