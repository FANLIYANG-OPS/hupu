#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"

if [[ -x android/gradlew ]]; then
    echo ">>> 构建 Android APK (Kotlin 原生) ..."
    (cd android && ./gradlew assembleDebug)
    APK="android/app/build/outputs/apk/debug/app-debug.apk"
    if [[ -f "$APK" ]]; then
        echo ""
        echo "APK: $(realpath "$APK")"
        echo "安装: adb install -r \"$APK\""
    fi
else
    echo "未找到 android/gradlew。请用 Android Studio 打开 android/ 目录，"
    echo "或在该目录执行: gradle wrapper && ./gradlew assembleDebug"
    exit 1
fi
