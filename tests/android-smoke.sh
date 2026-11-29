#!/bin/sh
# Instala el APK, comprueba que el motor carga y dibuja un trazo.
set -e
adb install "$1"
adb logcat -c
adb shell am start -W -n app.cherrypaint/.MainActivity
i=0
until adb logcat -d -s CherryPaint:I | grep -q 'CherryPaint listo'; do
  i=$((i + 1))
  if [ "$i" -gt 60 ]; then
    adb logcat -d > android-log.txt
    adb exec-out screencap -p > android-error.png
    echo 'La app no llegó a cargar el motor'
    exit 1
  fi
  sleep 2
done
sleep 5
adb shell input swipe 250 900 850 1300 600
sleep 3
adb exec-out screencap -p > android-dibujo.png
adb logcat -d > android-log.txt
adb shell pidof app.cherrypaint
