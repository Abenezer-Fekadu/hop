pkg=io.github.abenezerfekadu.hop
adb install -r "$1" >/dev/null
adb logcat -G 8M
adb shell am start -n $pkg/.MainActivity
sleep 25
echo "PROBE pid before: $(adb shell pidof $pkg)"
echo "PROBE providers"; adb shell dumpsys activity providers | grep -iE "$pkg" | head -20
echo "PROBE provider connections"; adb shell dumpsys activity providers | grep -E "ContentProviderRecord.*gms" -A25 | grep -E "Record|hop|stable" | grep -B1 hop | head
echo "PROBE services"; adb shell dumpsys activity services | grep -E "ConnectionRecord.*|ServiceRecord" | grep -B1 -iE "ProcessRecord.*hop" | head
adb shell dumpsys activity services com.google.android.gms | grep -iE "hop" | head
echo "PROBE package deps"; adb shell dumpsys activity processes | grep -E "\*APP\*.*$pkg|\*PERS.*$pkg" -A40 | grep -iE "packageDependencies|conProviders|connections|gms" | head -20
adb shell dumpsys activity processes | grep -iE "gms.*hop|hop.*gms" | head
adb shell am force-stop com.google.android.gms
sleep 8
echo "PROBE pid after: $(adb shell pidof $pkg)"
adb logcat -d -b all | grep -E "Killing [0-9]+:$pkg|am_kill.*$pkg|am_proc_died.*$pkg|$pkg.*depend" | head
echo "PROBE gms use in the app"; adb logcat -d | grep -E "Dynamite|GoogleApi|GmsClient|MlKit|ChimeraDyn" | head -12
