#!/usr/bin/env bash
# 将 Mesa 软件 OpenGL DLL 复制到发布目录（可选，需网络 + 7z）
set -euo pipefail

DEST="${1:?用法: bundle-mesa.sh <目标目录>}"
MESA_VERSION="${MESA_VERSION:-26.1.6}"
CACHE_DIR="$(cd "$(dirname "$0")/.." && pwd)/third_party/mesa-cache"
ARCHIVE="$CACHE_DIR/mesa3d-${MESA_VERSION}-release-msvc.7z"
URL="https://github.com/pal1000/mesa-dist-win/releases/download/${MESA_VERSION}/mesa3d-${MESA_VERSION}-release-msvc.7z"

mkdir -p "$CACHE_DIR" "$DEST"

if [[ ! -f "$ARCHIVE" ]]; then
    echo ">>> 下载 Mesa ${MESA_VERSION} (~70MB)..."
    if ! curl -L --retry 3 --connect-timeout 30 -o "$ARCHIVE" "$URL"; then
        echo "Mesa 下载失败，跳过捆绑。请在 Windows 上运行 scripts/setup-mesa-windows.ps1"
        exit 0
    fi
fi

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

if ! command -v 7z >/dev/null 2>&1; then
    echo "未安装 7z，跳过 Mesa 捆绑"
    exit 0
fi

7z x "$ARCHIVE" "-o$TMP" -y >/dev/null

copy_dll() {
    local name="$1"
    local src
    src=$(find "$TMP" -path "*/x64/$name" -print -quit)
    if [[ -n "$src" && -f "$src" ]]; then
        cp "$src" "$DEST/"
        echo "  + $name"
        return 0
    fi
    return 1
}

echo ">>> 复制 Mesa DLL 到 $DEST"
copy_dll opengl32.dll || true
copy_dll libgallium_wgl.dll || true
copy_dll dxil.dll || true

if [[ -f "$DEST/opengl32.dll" ]]; then
    : > "$DEST/hupu-crawler.exe.local"
    echo ">>> Mesa 捆绑完成"
else
    echo ">>> 未找到 opengl32.dll，跳过"
fi
