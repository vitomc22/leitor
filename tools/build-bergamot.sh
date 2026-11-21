#!/usr/bin/env bash
# Compila libbergamot_shim.so (+ bt_bench) para android-arm64 e/ou host.
# uso: tools/build-bergamot.sh [android|host|all]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEPS="${LEITOR_DEPS:-$ROOT/../leitor-deps}"
NDK="${ANDROID_NDK_HOME:-$HOME/Android/Sdk/ndk/28.2.13676358}"
SRC="$DEPS/bergamot-translator"
export CMAKE_POLICY_VERSION_MINIMUM=3.5
what="${1:-all}"
common=(-G Ninja -DCMAKE_BUILD_TYPE=Release -DBERGAMOT_SRC="$SRC")
if [[ $what == android || $what == all ]]; then
  cmake -S "$ROOT/crates/translate/cpp" -B "$DEPS/build/shim-android" "${common[@]}" \
    -DCMAKE_TOOLCHAIN_FILE="$NDK/build/cmake/android.toolchain.cmake" \
    -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-35 -DBUILD_ARCH=armv8-a \
    -DCMAKE_INSTALL_PREFIX="$DEPS/out/android"
  ninja -C "$DEPS/build/shim-android" install
fi
if [[ $what == host || $what == all ]]; then
  cmake -S "$ROOT/crates/translate/cpp" -B "$DEPS/build/shim-host" "${common[@]}" \
    -DBUILD_ARCH=x86-64-v2 -DCMAKE_INSTALL_PREFIX="$DEPS/out/host"
  ninja -C "$DEPS/build/shim-host" install
fi
