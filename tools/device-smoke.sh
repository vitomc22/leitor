#!/usr/bin/env bash
# Smoke test no aparelho: instala, abre um PDF do corpus, toca numa palavra
# conhecida (posição do gabarito), valida o cartão, erros no logcat e memória.
# uso: tools/device-smoke.sh [apk]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APK="${1:-$ROOT/android/build/leitor.apk}"
OUT="$ROOT/testdata/out"; mkdir -p "$OUT"
EXT=/sdcard/Android/data/br.leitor/files
PSS_MAX_KB="${PSS_MAX_KB:-350000}"
fail() { echo "FALHOU: $*"; exit 1; }

adb install -r "$APK" >/dev/null
adb shell pm grant br.leitor android.permission.POST_NOTIFICATIONS || true
adb shell mkdir -p $EXT
adb push "$ROOT/testdata/pdfs/one_column.pdf" $EXT/smoke.pdf >/dev/null
adb shell input keyevent KEYCODE_WAKEUP
adb shell am force-stop br.leitor
adb logcat -c
adb shell am start -n br.leitor/.MainActivity --es add $EXT/smoke.pdf >/dev/null

# Espera a página renderizar e lê a geometria.
view=""
for _ in $(seq 1 40); do
  view=$(adb logcat -d -s leitor:I | grep -oE 'VIEW page=[0-9]+ .*' | tail -1 || true)
  [[ -n $view ]] && break; sleep 0.5
done
[[ -n $view ]] || fail "página não renderizou"

# O livro pode reabrir na última página lida. Volta ao início tocando na
# margem esquerda da página (zona "anterior"), pois o smoke depende das
# coordenadas da página 0.
page=${view#*page=}; page=${page%% *}
if [[ $page -ne 0 ]]; then
  echo "livro abriu na página $page; voltando à página 0"
  (( page <= 50 )) || fail "livro na página $page; rode 'adb shell pm clear br.leitor' para um teste limpo"
  size=$(adb shell wm size | grep -oE '[0-9]+x[0-9]+')
  W=${size%x*}; H=${size#*x}
  adb logcat -c
  for _ in $(seq 1 "$page"); do adb shell input tap 20 $((H / 2)); sleep 0.4; done
  view=""
  for _ in $(seq 1 30); do
    view=$(adb logcat -d -s leitor:I | grep -oE 'VIEW page=0 .*' | tail -1 || true)
    [[ -n $view ]] && break; sleep 0.5
  done
  [[ -n $view ]] || fail "não voltou para a página 0 (x0=$W)"
fi
echo "geometria: $view"

# Palavra-alvo: 3ª palavra da 1ª linha do gabarito ("truth").
read -r X Y WORD < <(python3 -I - "$ROOT/testdata/pdfs/one_column.json" "$view" <<'PY'
import json, re, sys
truth = json.load(open(sys.argv[1]))["pages"][0]["words"]
v = dict(re.findall(r"(\w+)=([^ ]+)", sys.argv[2]))
cx0, cy0, _, _ = map(float, v["crop"].split(","))
s = float(v["scale"]); px, py = map(float, v["pan"].split(",")); dpr = float(v["dpr"])
ox, oy = map(float, v.get("origin", "0,0").split(","))
w = truth[2]
x = ((w["x0"] + w["x1"]) / 2 - cx0) * s + px + ox
y = ((w["y0"] + w["y1"]) / 2 - cy0) * s + py + oy
print(int(x * dpr), int(y * dpr), w["t"])
PY
)
echo "tocando '$WORD' em ($X, $Y)"
adb shell input tap "$X" "$Y"
sleep 2
adb exec-out screencap -p > "$OUT/smoke_card.png"
card=$(adb logcat -d -s leitor:I | grep -o 'CARD word=.*' | tail -1 || true)
ms=$(adb logcat -d -s leitor:I | grep -o 'CARD_MS [0-9.]*' | tail -1 | cut -d' ' -f2 || true)
[[ $card == "CARD word=$WORD"* ]] || fail "cartão esperado para '$WORD', obtido '$card'"
echo "cartão ok: $card em ${ms} ms (screenshot: $OUT/smoke_card.png)"

errs=$(adb logcat -d -s leitor:E | grep -c ' E leitor' || true)
[[ $errs -eq 0 ]] || { adb logcat -d -s leitor:E | tail -5; fail "$errs erros no logcat"; }
echo "logcat sem ERROR"

pss=$(adb shell dumpsys meminfo br.leitor | awk '/TOTAL PSS:/ {print $3}')
echo "PSS total: ${pss} kB (limite ${PSS_MAX_KB})"
[[ $pss -le $PSS_MAX_KB ]] || fail "memória acima do orçamento"
echo "SMOKE OK"
