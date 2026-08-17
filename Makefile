# 虎扑工具 — 常用构建入口
# 用法: make help

SHELL := /bin/bash
.PHONY: help test fmt clippy clean \
	desktop desktop-run desktop-linux \
	windows windows-gnu windows-msvc windows-release \
	android android-install

# Windows 交叉编译产物
WIN_EXE      := target/x86_64-pc-windows-gnu/release/hupu-crawler.exe
WIN_RELEASE  := target/x86_64-pc-windows-gnu/release/hupu-crawler-release
LINUX_BIN    := target/release/hupu-crawler
APK          := android/app/build/outputs/apk/debug/app-debug.apk

help: ## 显示帮助
	@echo "虎扑工具 Makefile"
	@echo ""
	@grep -E '^[a-zA-Z0-9_.-]+:.*##' $(MAKEFILE_LIST) | \
		awk 'BEGIN {FS = ":.*## "}; {printf "  \033[36m%-18s\033[0m %s\n", $$1, $$2}'

test: ## 运行 hupu-core 单元测试
	cargo test -p hupu-core

fmt: ## 格式化 Rust 代码
	cargo fmt --all

clippy: ## Rust 静态检查
	cargo clippy --workspace --all-targets

clean: ## 清理 cargo target
	cargo clean

desktop-linux: ## 编译 Linux 桌面端 (release)
	cargo build -p hupu-desktop --release
	@echo "输出: $(LINUX_BIN)"

desktop-run: ## 运行桌面端 (release)
	cargo run -p hupu-desktop --release

desktop: desktop-linux ## desktop-linux 别名

windows: ## 交叉编译 Windows 客户端 (cross + Docker，含发布包)
	./build-windows.sh cross
	mv target/x86_64-pc-windows-gnu/release/hupu-crawler-release/hupu-crawler.exe /mnt/c/Users/17799/Desktop/

windows-gnu: ## 交叉编译 Windows (本机 MinGW)
	./build-windows.sh gnu

windows-msvc: ## 交叉编译 Windows (cargo-xwin + MSVC)
	./build-windows.sh msvc

windows-release: windows ## windows 别名，强调产出发布包
	@test -d "$(WIN_RELEASE)" && echo "发布包: $(WIN_RELEASE)"

android: ## 构建 Android debug APK
	./build-android.sh

android-install: android ## 构建并 adb 安装 APK
	adb install -r "$(APK)"
