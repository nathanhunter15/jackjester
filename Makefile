# Uses CommandLineTools automatically if Xcode license has not been accepted
DEV_DIR := $(shell if [ -d /Library/Developer/CommandLineTools ]; then echo /Library/Developer/CommandLineTools; fi)
ENV_PREFIX := $(if $(DEV_DIR),DEVELOPER_DIR=$(DEV_DIR),)
SDK_PATH := $(shell $(ENV_PREFIX) xcrun --show-sdk-path 2>/dev/null)

.PHONY: build release test app clean install

build:
	$(ENV_PREFIX) cargo build

release:
	$(ENV_PREFIX) cargo build --release
	@ls -lh target/release/bobby

test:
	$(ENV_PREFIX) cargo test

app: release
	@mkdir -p JackJester.app/Contents/MacOS JackJester.app/Contents/Resources
	@cp target/release/bobby JackJester.app/Contents/MacOS/bobby
	@$(ENV_PREFIX) clang -O2 -fobjc-arc -isysroot "$(SDK_PATH)" -framework Cocoa -framework WebKit macos/BobbyApp.m -o JackJester.app/Contents/MacOS/JackJester
	@printf '<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n<plist version="1.0"><dict>\n  <key>CFBundleName</key><string>JackJester</string>\n  <key>CFBundleDisplayName</key><string>JackJester</string>\n  <key>CFBundleIdentifier</key><string>com.jackjester.studio</string>\n  <key>CFBundleVersion</key><string>0.2.0</string>\n  <key>CFBundleShortVersionString</key><string>0.2.0</string>\n  <key>CFBundleExecutable</key><string>JackJester</string>\n  <key>CFBundlePackageType</key><string>APPL</string>\n  <key>NSHighResolutionCapable</key><true/>\n</dict></plist>\n' > JackJester.app/Contents/Info.plist
	@ls -lh JackJester.app/Contents/MacOS/

install: release
	cp target/release/bobby /usr/local/bin/bobby 2>/dev/null || cp target/release/bobby ~/.local/bin/bobby

clean:
	$(ENV_PREFIX) cargo clean
	rm -rf Bobby.app JackJester.app
