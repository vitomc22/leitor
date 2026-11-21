#!/usr/bin/env bash
# Monta o APK sem Gradle: cargo-ndk → javac → d8 → aapt2 → zipalign → apksigner.
# uso: tools/build-apk.sh [release|debug]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEPS="${LEITOR_DEPS:-$ROOT/../leitor-deps}"
SDK="${ANDROID_HOME:-$HOME/Android/Sdk}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$SDK/ndk/28.2.13676358}"
BT="$SDK/build-tools/36.0.0"
JAR="$SDK/platforms/android-35/android.jar"
PROFILE="${1:-release}"
OUT="$ROOT/android/build"
APK="$OUT/leitor.apk"
FEATURES="${LEITOR_FEATURES:-}"
rm -rf "$OUT" && mkdir -p "$OUT"/{classes,dex,lib/arm64-v8a,assets/model,assets/ocr,res}

# 1. Rust
source "$HOME/.cargo/env"
flag=(); [[ $PROFILE == release ]] && flag=(--release)
feat=(); [[ -n $FEATURES ]] && feat=(--no-default-features --features "$FEATURES")
(cd "$ROOT" && cargo ndk -t arm64-v8a -P 35 build -p app --lib "${flag[@]}" "${feat[@]}")
cp "$ROOT/target/aarch64-linux-android/$PROFILE/libleitor.so" "$OUT/lib/arm64-v8a/"
cp "$DEPS/out/android/lib/libbergamot_shim.so" "$OUT/lib/arm64-v8a/"
cp "$DEPS/pdfium-android-arm64/lib/libpdfium.so" "$OUT/lib/arm64-v8a/"
"$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip" --strip-unneeded "$OUT"/lib/arm64-v8a/*.so

# 2. Java
javac -source 17 -target 17 -cp "$JAR" -d "$OUT/classes" "$ROOT"/android/app/src/main/java/br/leitor/*.java 2>&1 | grep -v "^warning\|^Note" || true
"$BT/d8" --release --min-api 35 --lib "$JAR" --output "$OUT/dex" $(find "$OUT/classes" -name '*.class')

# 3. Assets
cp "$DEPS/models/enpt-base/"* "$OUT/assets/model/"
cp "$DEPS/lexicon.sqlite" "$OUT/assets/"
if [[ -z $FEATURES || $FEATURES == *ocr* ]]; then cp "$DEPS/ocr-models/"*.onnx "$OUT/assets/ocr/"; fi

# 4. Recursos + manifest
"$BT/aapt2" compile --dir "$ROOT/android/app/src/main/res" -o "$OUT/res.zip"
"$BT/aapt2" link -o "$OUT/base.apk" -I "$JAR" --manifest "$ROOT/android/app/src/main/AndroidManifest.xml" \
  -A "$OUT/assets" "$OUT/res.zip" --min-sdk-version 35 --target-sdk-version 35
(cd "$OUT" && cp dex/classes.dex . && zip -q base.apk classes.dex && zip -q -r base.apk lib)

# 5. Alinhar e assinar (chave de debug local)
KS="$HOME/.android/debug.keystore"
if [[ ! -f $KS ]]; then
  mkdir -p "$HOME/.android"
  keytool -genkeypair -keystore "$KS" -storepass android -keypass android -alias androiddebugkey \
    -dname "CN=Android Debug,O=Android,C=US" -keyalg RSA -keysize 2048 -validity 10000 >/dev/null
fi
"$BT/zipalign" -f -P 16 4 "$OUT/base.apk" "$OUT/aligned.apk"
"$BT/apksigner" sign --ks "$KS" --ks-pass pass:android --key-pass pass:android --out "$APK" "$OUT/aligned.apk"
ls -la "$APK"
