#!/usr/bin/env bash
# Compila o núcleo nativo Rust (arm64-v8a) e monta o APK Android nativo (Kotlin + Compose) via Gradle.
# uso: tools/build-apk.sh [release|debug]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SDK="${ANDROID_HOME:-$HOME/Android/Sdk}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$SDK/ndk/28.2.13676358}"
export JAVA_HOME="${JAVA_HOME:-$HOME/.local/jdk/jdk-17.0.21.1+2}"
PROFILE="${1:-release}"
FEATURES="${LEITOR_FEATURES:-}"

# 1. Núcleo nativo Rust (libleitor.so)
source "$HOME/.cargo/env"
flag=(); [[ $PROFILE == release ]] && flag=(--release)
feat=(); [[ -n $FEATURES ]] && feat=(--no-default-features --features "$FEATURES")
(cd "$ROOT" && cargo ndk -t arm64-v8a -P 35 build -p app --lib "${flag[@]}" "${feat[@]}")
"$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip" --strip-unneeded \
  "$ROOT/target/aarch64-linux-android/$PROFILE/libleitor.so"

# 2. App Android Kotlin + Jetpack Compose via Gradle
TASK="assembleRelease"
APK_SRC="$ROOT/android/app/build/outputs/apk/release/app-release.apk"
if [[ $PROFILE == debug ]]; then
  TASK="assembleDebug"
  APK_SRC="$ROOT/android/app/build/outputs/apk/debug/app-debug.apk"
fi

"$ROOT/android/gradlew" -p "$ROOT/android" "$TASK" -PrustProfile="$PROFILE"

mkdir -p "$ROOT/android/build"
cp "$APK_SRC" "$ROOT/android/build/leitor.apk"
ls -lh "$ROOT/android/build/leitor.apk"
