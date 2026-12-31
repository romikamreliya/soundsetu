#!/bin/sh
# Phase 0 spikes C and F. Needs: phone on USB, near the PC speaker, unlocked when asked.
# Build and install first: ./gradlew assembleDebug && adb install -r -g build/outputs/apk/debug/*.apk
cd "$(dirname "$0")"
P=io.github.romikamreliya.soundsetu.spike
T=../win-audio/target/debug/win-audio-spike.exe
locked() { adb shell dumpsys window | grep -q "isKeyguardShowing=true"; }
wait_unlock() {
  i=0
  while locked; do i=$((i + 1)); [ $i -gt 240 ] && echo "phone was not unlocked" && exit 1; sleep 1; done
}
start() { adb shell am force-stop $P; adb logcat -c; adb shell am start -W -n $P/spike.MainActivity "$@" | grep -E "Status|Error"; sleep 2; }
lock() { adb shell input keyevent 223; sleep 8; locked && echo "phone is locked" || echo "PHONE IS NOT LOCKED"; }
adb forward tcp:4010 tcp:4010 >/dev/null
wait_unlock
echo "=== 1. screen on"; start; $T phone-test 10
echo "=== 2. locked before the mic opens, service had the mic type"; start; lock; $T phone-test 10
adb logcat -d -s spike:I | grep spike | tail -3
wait_unlock
echo "=== 3. locked, service had no mic type"; start --ez mic false; lock; $T phone-test 10
adb logcat -d -s spike:I | grep spike | tail -3
adb shell am force-stop $P
