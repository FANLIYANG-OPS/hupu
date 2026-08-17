#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
source "$HOME/.cargo/env"

ABI_LIST="${1:-arm64-v8a,armeabi-v7a}"
PROFILE="${2:-release}"

declare -A ABI_TARGET=(
    ["arm64-v8a"]="aarch64-linux-android"
    ["armeabi-v7a"]="armv7-linux-androideabi"
)

IFS=',' read -ra ABIS <<< "$ABI_LIST"
JNI_DIR="android/app/src/main/jniLibs"

echo ">>> 构建 Android native 库 (profile=$PROFILE) ..."
rm -rf "$JNI_DIR"
mkdir -p "$JNI_DIR"

if command -v cargo-ndk >/dev/null 2>&1; then
    TARGETS=()
    for abi in "${ABIS[@]}"; do
        TARGETS+=("-t" "$abi")
    done
    cargo ndk "${TARGETS[@]}" -o "$JNI_DIR" build -p hupu-ffi --"$PROFILE"
else
    echo "未找到 cargo-ndk，尝试使用 NDK 手动交叉编译 ..."
    : "${ANDROID_NDK_HOME:?请设置 ANDROID_NDK_HOME 或安装 cargo-ndk: cargo install cargo-ndk}"
    NDK_BIN="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
    WRAP_BIN="$(mktemp -d)"
    ln -sf "$NDK_BIN/aarch64-linux-android23-clang" "$WRAP_BIN/aarch64-linux-android-clang"
    ln -sf "$NDK_BIN/aarch64-linux-android23-clang++" "$WRAP_BIN/aarch64-linux-android-clang++"
    ln -sf "$NDK_BIN/armv7a-linux-androideabi23-clang" "$WRAP_BIN/armv7-linux-androideabi-clang"
    ln -sf "$NDK_BIN/armv7a-linux-androideabi23-clang++" "$WRAP_BIN/armv7-linux-androideabi-clang++"
    ln -sf "$NDK_BIN/llvm-ar" "$WRAP_BIN/llvm-ar"
    export PATH="$WRAP_BIN:$NDK_BIN:$PATH"
    export CC_aarch64_linux_android="$NDK_BIN/aarch64-linux-android23-clang"
    export CXX_aarch64_linux_android="$NDK_BIN/aarch64-linux-android23-clang++"
    export AR_aarch64_linux_android="$NDK_BIN/llvm-ar"
    export CC_armv7_linux_androideabi="$NDK_BIN/armv7a-linux-androideabi23-clang"
    export CXX_armv7_linux_androideabi="$NDK_BIN/armv7a-linux-androideabi23-clang++"
    export AR_armv7_linux_androideabi="$NDK_BIN/llvm-ar"
    for abi in "${ABIS[@]}"; do
        target="${ABI_TARGET[$abi]}"
        rustup target add "$target" 2>/dev/null || true
        cargo build -p hupu-ffi --"$PROFILE" --target "$target"
        mkdir -p "$JNI_DIR/$abi"
        cp "target/$target/$PROFILE/libhupu_ffi.so" "$JNI_DIR/$abi/"
    done
fi

echo ""
echo ">>> native 库已输出到 $JNI_DIR"
find "$JNI_DIR" -name '*.so' -exec ls -lh {} \;

if command -v ./android/gradlew >/dev/null 2>&1 || [[ -x android/gradlew ]]; then
    echo ""
    echo ">>> 构建 APK ..."
    (cd android && ./gradlew assembleDebug)
    APK="android/app/build/outputs/apk/debug/app-debug.apk"
    if [[ -f "$APK" ]]; then
        echo ""
        echo "APK: $(realpath "$APK")"
        echo "安装: adb install -r \"$APK\""
    fi
else
    echo ""
    echo "未找到 android/gradlew。请用 Android Studio 打开 android/ 目录，"
    echo "或在该目录执行: gradle wrapper && ./gradlew assembleDebug"
    echo ""
    echo "native .so 已就绪，复制到 Android 项目的 jniLibs 后即可编译。"
fi
