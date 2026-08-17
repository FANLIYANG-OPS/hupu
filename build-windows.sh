#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
source "$HOME/.cargo/env"

# 构建方式: cross (默认, 需 Docker) | msvc (cargo-xwin, 需 clang) | gnu (本机 mingw)
METHOD="${1:-cross}"

build_cross() {
    if ! command -v docker >/dev/null 2>&1; then
        echo "需要 Docker。请安装 Docker 或使用: $0 gnu / $0 msvc"
        exit 1
    fi
    if ! command -v cross >/dev/null 2>&1; then
        echo "安装 cross ..."
        cargo install cross --git https://github.com/cross-rs/cross
    fi
    rustup target add x86_64-pc-windows-gnu 2>/dev/null || true
    echo ">>> 使用 cross + Docker 交叉编译 Windows exe (GNU) ..."
    cross build --release -p hupu-desktop --target x86_64-pc-windows-gnu
    OUT="target/x86_64-pc-windows-gnu/release/hupu-crawler.exe"
}

build_msvc() {
    if ! command -v cargo-xwin >/dev/null 2>&1; then
        echo "安装 cargo-xwin ..."
        cargo install cargo-xwin --locked
    fi
    if ! command -v clang-cl >/dev/null 2>&1; then
        echo "MSVC 方式还需 clang: sudo apt install clang"
        exit 1
    fi
    rustup target add x86_64-pc-windows-msvc 2>/dev/null || true
    echo ">>> 使用 cargo-xwin 交叉编译 Windows exe (MSVC) ..."
    cargo xwin build --release -p hupu-desktop --target x86_64-pc-windows-msvc
    OUT="target/x86_64-pc-windows-msvc/release/hupu-crawler.exe"
}

build_gnu() {
    if ! command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
        echo "请先安装 mingw-w64: sudo apt install mingw-w64"
        exit 1
    fi
    rustup target add x86_64-pc-windows-gnu 2>/dev/null || true
    echo ">>> 使用本机 MinGW 交叉编译 Windows exe ..."
    cargo build --release -p hupu-desktop --target x86_64-pc-windows-gnu
    OUT="target/x86_64-pc-windows-gnu/release/hupu-crawler.exe"
}

case "$METHOD" in
    cross|docker) build_cross ;;
    msvc|xwin)    build_msvc ;;
    gnu|mingw)    build_gnu ;;
    *)
        echo "用法: $0 [cross|msvc|gnu]"
        echo "  cross  - Docker + cross（推荐，WSL 无需 sudo）"
        echo "  gnu    - 本机 mingw-w64"
        echo "  msvc   - cargo-xwin + clang"
        exit 1
        ;;
esac

if [[ -f "$OUT" ]]; then
    ls -lh "$OUT"
    file "$OUT" || true

    RELEASE_DIR="$(dirname "$OUT")/hupu-crawler-release"
    rm -rf "$RELEASE_DIR"
    mkdir -p "$RELEASE_DIR"
    cp "$OUT" "$RELEASE_DIR/"
    cp dist/启动.bat "$RELEASE_DIR/" 2>/dev/null || true
    cp scripts/setup-mesa-windows.ps1 "$RELEASE_DIR/" 2>/dev/null || true
    cp scripts/setup-mesa.cmd "$RELEASE_DIR/" 2>/dev/null || true
    bash scripts/bundle-mesa.sh "$RELEASE_DIR" || true

    echo ""
    echo "构建成功: $(realpath "$OUT")"
    echo "发布包:   $(realpath "$RELEASE_DIR")"
    echo ""
    echo "在 Windows 上使用:"
    echo "  1. 复制 hupu-crawler-release 整个文件夹到 Windows"
    echo "  2. 若无 opengl32.dll，先运行 setup-mesa-windows.ps1"
    echo "  3. 双击 启动.bat 或 hupu-crawler.exe"
    echo ""
    echo "WSL 快速复制到 Windows 桌面示例:"
    WIN_USER="${USER:-fly}"
    echo "  cp -r \"$RELEASE_DIR\" /mnt/c/Users/$WIN_USER/Desktop/"
else
    echo "未找到输出: $OUT"
    exit 1
fi
