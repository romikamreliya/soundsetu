#!/bin/bash
# Use the phone with this PC before the app can do it. Needs USB debugging, and both on the same
# network. Ctrl+C stops it.
#   phone-mic.sh listen [minutes]    hear the phone's mic on the PC speaker, quietly
#   phone-mic.sh mic [minutes]       give the phone's mic to PC apps as "CABLE Output"
#   phone-mic.sh speaker [minutes]   play the PC's sound on the phone
#   phone-mic.sh both [minutes]      mic and speaker
set -u
cd "$(dirname "$0")/.."
export MSYS_NO_PATHCONV=1
ADB=${ADB:-adb}
PC=target/release/soundsetu-cli
PHONE=/data/local/tmp/soundsetu-cli
MODE=${1:-both} LIMIT=$((${2:-120} * 60))
case $MODE in listen | mic | speaker | both) ;; *) sed -n 2,8p "$0"; exit 1 ;; esac

$ADB shell pkill -f $PHONE
$ADB push target/aarch64-linux-android/release/soundsetu-cli $PHONE > /dev/null || exit 1
$ADB shell chmod +x $PHONE
echo "waiting for the phone's Wi-Fi..."
for _ in $(seq 600); do
  ip=$($ADB shell ip -4 addr show wlan0 2> /dev/null | grep -oE 'inet [0-9.]+' | cut -d' ' -f2)
  [ -n "$ip" ] && break
  sleep 2
done
[ -n "$ip" ] || { echo "the phone has no Wi-Fi"; exit 1; }

# run PORT "command for the phone" command for the PC...
# Starts again when the connection is lost.
END=$((SECONDS + LIMIT))
run() {
  local port=$1 phone=$2 log target remote
  shift 2
  log=$(mktemp)
  while [ $SECONDS -lt $END ]; do
    $ADB shell "$PHONE $phone --listen $ip:$port --seconds $((END - SECONDS))" > "$log" 2>&1 < /dev/null &
    remote=$!
    for _ in $(seq 20); do
      target=$(grep -oE "$ip:[0-9]+#[0-9a-f]+" "$log") && break
      sleep 0.5
    done
    # the phone keeps waiting for us until someone connects
    while kill -0 $remote 2> /dev/null && [ $SECONDS -lt $END ]; do
      $PC "$@" --connect "$target" --seconds $((END - SECONDS))
      sleep 1
    done
    tail -2 "$log"
    echo "port $port: starting again"
    sleep 1
  done
}
MIC="send --from mic --quality voice"
case $MODE in
  listen) run 47800 "$MIC" receive --to speaker --volume 0.3 ;;
  mic | both) run 47800 "$MIC" receive --to "speaker:CABLE Input" & ;;&
  speaker | both) run 47801 "receive --to speaker --volume 0.5" send --from system --quality music & ;;
esac
wait
