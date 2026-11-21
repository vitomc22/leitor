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
# Patch: libstdc++ novo não inclui <cstdint> transitivamente.
QS="$SRC/3rd_party/marian-dev/src/microsoft/quicksand.h"
grep -q '#include <cstdint>' "$QS" || sed -i '0,/#include/s//#include <cstdint>\n#include/' "$QS"
# Patch: clang ≥ 16 rejeita este constexpr no código de treino do sentencepiece.
TI="$SRC/3rd_party/marian-dev/src/3rd_party/sentencepiece/src/trainer_interface.cc"
# Patch: compiladores novos geram warnings que o Marian promove a erro.
sed -i 's/list(APPEND ALL_WARNINGS -Wall; -Werror; -Wextra;/list(APPEND ALL_WARNINGS -Wall; -Wextra;/' "$SRC/3rd_party/marian-dev/CMakeLists.txt"
sed -i 's/  constexpr unicode_script::ScriptType kAnyType =/  const unicode_script::ScriptType kAnyType =/' "$TI"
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
    -DBUILD_ARCH=x86-64-v2 -DCMAKE_INSTALL_PREFIX="$DEPS/out/host" -DCMAKE_INSTALL_LIBDIR=lib -DUSE_RUY_SGEMM=ON -DUSE_RUY=ON \
    -DCMAKE_C_COMPILER=clang -DCMAKE_CXX_COMPILER=clang++
  ninja -C "$DEPS/build/shim-host" install
fi
