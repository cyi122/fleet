#!/usr/bin/env bash
set -euo pipefail

unset HOMEBREW_ASK
export IPHONEOS_DEPLOYMENT_TARGET="16.0"

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

npm run build

if [ ! -f "src-tauri/gen/apple/project.yml" ]; then
  npm run tauri -- ios init --ci --skip-targets-install
fi

# cyi 修改版图标以 base64 文本入库（连接器推不了二进制），构建时解码生成各尺寸
if [ -f "$ROOT_DIR/src-tauri/icons/icon.png.b64" ]; then
  mkdir -p "$ROOT_DIR/src-tauri/icons/ios"
  base64 -D -i "$ROOT_DIR/src-tauri/icons/icon.png.b64" -o "$ROOT_DIR/src-tauri/icons/icon.png" 2>/dev/null || base64 -d "$ROOT_DIR/src-tauri/icons/icon.png.b64" > "$ROOT_DIR/src-tauri/icons/icon.png"
  for sz in 20 29 40 58 60 76 80 87 120 152 167 180 1024; do
    sips -z $sz $sz "$ROOT_DIR/src-tauri/icons/icon.png" --out "$ROOT_DIR/src-tauri/icons/ios/AppIcon-${sz}.png" >/dev/null 2>&1 || true
  done
fi

# 按 AppIcon.appiconset/Contents.json 的文件名逐个覆盖生成（文件名对不上图标不会生效）
ICONSET="$ROOT_DIR/src-tauri/gen/apple/Assets.xcassets/AppIcon.appiconset"
if [ -f "$ROOT_DIR/src-tauri/icons/icon.png" ] && [ -f "$ICONSET/Contents.json" ]; then
  python3 - "$ICONSET" "$ROOT_DIR/src-tauri/icons/icon.png" <<'PYEOF'
import json, pathlib, subprocess, sys
iconset = pathlib.Path(sys.argv[1]); src = sys.argv[2]
data = json.loads((iconset / "Contents.json").read_text())
for img in data.get("images", []):
    fn = img.get("filename")
    if not fn:
        continue
    size = float(img.get("size", "1024x1024").split("x")[0])
    scale = float(img.get("scale", "1x").rstrip("x"))
    px = int(round(size * scale))
    subprocess.run(["sips", "-z", str(px), str(px), src, "--out", str(iconset / fn)],
                   check=True, capture_output=True)
    print("icon", fn, px)
PYEOF
fi

cargo build --manifest-path src-tauri/Cargo.toml --target aarch64-apple-ios --release --lib --features tauri/custom-protocol

LIB_SRC="$ROOT_DIR/src-tauri/target/aarch64-apple-ios/release/libmulti_agent_account_manager_lib.a"
LIB_DST_DIR="$ROOT_DIR/src-tauri/gen/apple/Externals/arm64/release"
if [ ! -f "$LIB_SRC" ]; then
  echo "未找到编译后的 iOS 静态库: $LIB_SRC" >&2
  exit 1
fi
mkdir -p "$LIB_DST_DIR"
cp -f "$LIB_SRC" "$LIB_DST_DIR/libapp.a"

python3 - "$ROOT_DIR/src-tauri/gen/apple/project.yml" "$ROOT_DIR/src-tauri/tauri.conf.json" <<'PY'
import json
import pathlib
import re
import sys

path = pathlib.Path(sys.argv[1])
app_version = json.loads(pathlib.Path(sys.argv[2]).read_text(encoding="utf-8"))["version"]
text = path.read_text(encoding="utf-8")
orig = text

text = re.sub(
    r"(?m)^(\s*CFBundleShortVersionString:\s*).*$",
    rf'\1"{app_version}"',
    text,
)
text = re.sub(
    r"(?m)^(\s*CFBundleVersion:\s*).*$",
    rf'\1"{app_version}"',
    text,
)

if "- sdk: Network.framework" not in text:
    anchor = "      - sdk: WebKit.framework\n"
    if anchor in text:
        text = text.replace(anchor, anchor + "      - sdk: Network.framework\n", 1)
if "- sdk: AVFoundation.framework" not in text:
    anchor = "      - sdk: Network.framework\n"
    if anchor in text:
        text = text.replace(anchor, anchor + "      - sdk: AVFoundation.framework\n", 1)
for sdk_dep in ("CoreFoundation.framework", "SystemConfiguration.framework", "libresolv.tbd"):
    dep_line = f"- sdk: {sdk_dep}"
    if dep_line not in text:
        anchor = "      - sdk: AVFoundation.framework\n"
        if anchor in text:
            text = text.replace(anchor, f"{anchor}      {dep_line}\n", 1)

text = text.replace("      PRODUCT_NAME: 叠号\n", "      PRODUCT_NAME: AccountManager\n")
text = text.replace("      PRODUCT_NAME: 舰队\n", "      PRODUCT_NAME: AccountManager\n")
text = text.replace("CFBundleDisplayName: 叠号", "CFBundleDisplayName: 舰队")
if "        CFBundleDisplayName:" not in text:
    text = text.replace(
        "        LSRequiresIPhoneOS: true\n",
        "        CFBundleDisplayName: 舰队\n        LSRequiresIPhoneOS: true\n",
        1,
    )
for key in ("LSSupportsOpeningDocumentsInPlace", "UIFileSharingEnabled"):
    if f"        {key}:" not in text:
        anchor = "        LSRequiresIPhoneOS: true\n"
        text = text.replace(anchor, f"{anchor}        {key}: true\n", 1)
# 本地化声明必须注入 project.yml：src-tauri/Info.ios.plist 不会被
# tauri ios init / xcodegen 合并（0.3.11 IPA 实证 Info.plist 里
# DevelopmentRegion=en、无 CFBundleLocalizations，键盘工具栏
# Done 不变「完成」）。只声明 zh-Hans：包内无 .lproj，UIKit
# 系统文案（Done 等）按此固定中文，不随设备语言漂移。
if "        CFBundleDevelopmentRegion:" not in text:
    anchor = "        LSRequiresIPhoneOS: true\n"
    text = text.replace(
        anchor,
        anchor + "        CFBundleDevelopmentRegion: zh-Hans\n",
        1,
    )
else:
    text = re.sub(
        r"(?m)^(        CFBundleDevelopmentRegion:\s*).*$",
        r"\g<1>zh-Hans",
        text,
    )
if "        CFBundleLocalizations:" not in text:
    anchor = "        CFBundleDevelopmentRegion: zh-Hans\n"
    text = text.replace(
        anchor,
        anchor + "        CFBundleLocalizations:\n          - zh-Hans\n",
        1,
    )
if "        NSLocalNetworkUsageDescription:" not in text:
    text = text.replace(
        "        LSRequiresIPhoneOS: true\n",
        "        LSRequiresIPhoneOS: true\n        NSLocalNetworkUsageDescription: 用于局域网多端加密同步账号与登录态\n",
        1,
    )
if "        NSCameraUsageDescription:" not in text:
    text = text.replace(
        "        NSLocalNetworkUsageDescription: 用于局域网多端加密同步账号与登录态\n",
        "        NSLocalNetworkUsageDescription: 用于局域网多端加密同步账号与登录态\n        NSCameraUsageDescription: 用于扫描局域网同步二维码，快速导入账号与登录态\n",
        1,
    )
if "        NSMicrophoneUsageDescription:" not in text:
    text = text.replace(
        "        NSCameraUsageDescription: 用于扫描局域网同步二维码，快速导入账号与登录态\n",
        "        NSCameraUsageDescription: 用于扫描局域网同步二维码，快速导入账号与登录态\n        NSMicrophoneUsageDescription: 用于在 AI 助手页面中进行实时语音对话\n",
        1,
    )
if "        NSAppTransportSecurity:" not in text:
    text = text.replace(
        "        LSRequiresIPhoneOS: true\n",
        "        LSRequiresIPhoneOS: true\n        NSAppTransportSecurity:\n          NSAllowsLocalNetworking: true\n",
        1,
    )

text = text.replace("      - path: LaunchScreen.storyboard\n", "")
text = text.replace("        UILaunchStoryboardName: LaunchScreen\n", "        UILaunchScreen: {}\n")

old_script = '          npm run -- tauri ios xcode-script'
new_script = '          [ "${SKIP_TAURI_XCODE_SCRIPT:-0}" = "1" ] || npm run -- tauri ios xcode-script'
if new_script not in text and old_script in text:
    text = text.replace(old_script, new_script, 1)

icons_block = (
    "        CFBundleIcons:\n"
    "          CFBundlePrimaryIcon:\n"
    "            CFBundleIconFiles:\n"
    "              - AppIcon60x60\n"
    "        CFBundleIcons~ipad:\n"
    "          CFBundlePrimaryIcon:\n"
    "            CFBundleIconFiles:\n"
    "              - AppIcon60x60\n"
    "              - AppIcon76x76\n"
    "              - AppIcon83.5x83.5\n"
)

text = text.replace("      - path: Assets.xcassets\n", "")
if "CFBundleIcons:" not in text:
    launch_anchor = "        UILaunchScreen: {}\n"
    if launch_anchor in text:
        text = text.replace(launch_anchor, launch_anchor + icons_block, 1)

if text != orig:
    path.write_text(text, encoding="utf-8")
PY

(
  cd "$ROOT_DIR/src-tauri/gen/apple"
  xcodegen generate --spec project.yml
)

OUT_DIR="$ROOT_DIR/src-tauri/target/ios"
BUILD_DIR="$OUT_DIR/Build"
SYM_DIR="$OUT_DIR/Sym"
OBJ_DIR="$OUT_DIR/Obj"
PAYLOAD_DIR="$OUT_DIR/Payload"
IPA_PATH="$OUT_DIR/fleet-ios-unsigned.ipa"

rm -rf "$BUILD_DIR" "$PAYLOAD_DIR" "$IPA_PATH"
mkdir -p "$BUILD_DIR" "$SYM_DIR" "$OBJ_DIR"

SKIP_TAURI_XCODE_SCRIPT=1 xcodebuild \
  -project "$ROOT_DIR/src-tauri/gen/apple/multi-agent-account-manager.xcodeproj" \
  -target "multi-agent-account-manager_iOS" \
  -configuration release \
  -sdk iphoneos \
  CONFIGURATION_BUILD_DIR="$BUILD_DIR" \
  SYMROOT="$SYM_DIR" \
  OBJROOT="$OBJ_DIR" \
  ARCHS=arm64 \
  ONLY_ACTIVE_ARCH=YES \
  CODE_SIGNING_ALLOWED=NO \
  CODE_SIGNING_REQUIRED=NO \
  CODE_SIGN_IDENTITY="" \
  DEVELOPMENT_TEAM="" \
  IPHONEOS_DEPLOYMENT_TARGET=16.0 \
  build

APP_PATH="$(find "$BUILD_DIR" -maxdepth 1 -name '*.app' -print -quit)"
if [ -z "$APP_PATH" ] || [ ! -d "$APP_PATH" ]; then
  echo "未找到构建产物 .app" >&2
  exit 1
fi

ICON_SRC_DIR="$ROOT_DIR/src-tauri/gen/apple/Assets.xcassets/AppIcon.appiconset"
cp -f "$ICON_SRC_DIR/AppIcon-60x60@2x.png" "$APP_PATH/AppIcon60x60@2x.png"
cp -f "$ICON_SRC_DIR/AppIcon-60x60@3x.png" "$APP_PATH/AppIcon60x60@3x.png"
cp -f "$ICON_SRC_DIR/AppIcon-76x76@2x.png" "$APP_PATH/AppIcon76x76@2x~ipad.png"
cp -f "$ICON_SRC_DIR/AppIcon-83.5x83.5@2x.png" "$APP_PATH/AppIcon83.5x83.5@2x~ipad.png"

if [ ! -f "$APP_PATH/Assets.car" ] && [ ! -f "$APP_PATH/AppIcon60x60@2x.png" ]; then
  echo "构建产物缺少 AppIcon（未生成 Assets.car 且无兜底 PNG）" >&2
  exit 1
fi
if ! plutil -p "$APP_PATH/Info.plist" | grep -q "CFBundleIcons"; then
  echo "构建产物 Info.plist 缺少 CFBundleIcons" >&2
  exit 1
fi
# 本地化断言：声明没进最终 Info.plist 就让构建失败，不再悄悄
# 发出 Done 英文的包（Info.ios.plist 未合并的教训）。
DEV_REGION="$(plutil -extract CFBundleDevelopmentRegion raw -o - "$APP_PATH/Info.plist" 2>/dev/null || true)"
if [ "$DEV_REGION" != "zh-Hans" ]; then
  echo "构建产物 Info.plist CFBundleDevelopmentRegion=$DEV_REGION，期望 zh-Hans" >&2
  exit 1
fi
if ! plutil -p "$APP_PATH/Info.plist" | grep -q "CFBundleLocalizations"; then
  echo "构建产物 Info.plist 缺少 CFBundleLocalizations" >&2
  exit 1
fi

mkdir -p "$PAYLOAD_DIR"
cp -R "$APP_PATH" "$PAYLOAD_DIR/"
APP_BASENAME="$(basename "$APP_PATH")"
rm -rf "$PAYLOAD_DIR/$APP_BASENAME/_CodeSignature"

(
  cd "$OUT_DIR"
  zip -qry "fleet-ios-unsigned.ipa" "Payload"
)
rm -rf "$PAYLOAD_DIR"

echo "Generated unsigned IPA: $IPA_PATH"
ls -lh "$IPA_PATH"
