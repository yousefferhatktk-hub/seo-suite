#!/usr/bin/env bash
# CI: installs the APK on the emulator and checks that the app starts and its page loads.
set -u
PKG=com.seosuite.app
adb install -r apk/*.apk || { echo "::error::adb install failed"; exit 1; }
adb logcat -c
adb shell pm grant $PKG android.permission.POST_NOTIFICATIONS || true
adb shell monkey -p $PKG -c android.intent.category.LAUNCHER 1
sleep 25
fail=0
adb shell pidof $PKG > /dev/null || { echo "::error::app is not running after start"; fail=1; }
adb logcat -d > logcat.txt
grep -E "FATAL EXCEPTION|panicked at|Fatal signal" -A8 logcat.txt | head -30 | while IFS= read -r l; do echo "::error::$l"; done
if grep -qE "FATAL EXCEPTION|panicked at|Fatal signal" logcat.txt; then fail=1; fi
adb shell uiautomator dump /sdcard/ui.xml > /dev/null 2>&1
adb shell cat /sdcard/ui.xml > ui.xml 2> /dev/null
texts=$(grep -oE 'text="[^"]+"' ui.xml | head -12 | tr '\n' ' ')
echo "::notice::Screen text: $texts"
grep -q "Yeni proje" ui.xml || { echo "::error::start screen not found"; fail=1; }
grep -iE "Console.*(error|Uncaught)" logcat.txt | head -5 | while IFS= read -r l; do echo "::warning::$l"; done
exit $fail
