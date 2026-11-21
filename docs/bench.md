# Benchmarks — Fase 0 (e validações das fases seguintes)

Aparelho: incar ZB10S, RK3562 (4× Cortex-A53 2,0 GHz, sem dotprod), 2,87 GB RAM,
Android 15 (ver `docs/device.md`). Medido em 2026-11-21 com o APK release.
Reproduzir: `adb push testdata/pdfs/big_800.pdf testdata/text/prose_en.txt /sdcard/Android/data/br.leitor/files/`
e `adb shell am start -n br.leitor/.MainActivity --es bench 1` → `bench.json` na mesma pasta.

## Resultados

| Métrica | Valor | Meta / observação |
|---|---|---|
| Render página A4 a 800 px de largura | **64–68 ms** | pdfium, BGRx + flag cinza |
| Render página A4 a 1280 px | **86–102 ms** | |
| Extração de texto (FPDFText) | **38 ms/página** | |
| Análise (palavras, colunas, frases) | **7 ms/página** | |
| Abrir PDF de 820 páginas | **70–104 ms** | sem OOM ✓ |
| Tradução, 1 worker | **63–65 palavras/s** | meta ≥ 40 ✓ |
| Tradução, 2 workers | **98–105 palavras/s** | custa +200 MB (ver RAM) |
| Carga do modelo | 0,3–0,8 s | primeira frase traduzida: ~1,1 s (preparo dos pesos) |
| Virar página (pedido → bitmap na tela) | **~80 ms** (12 viradas) | meta < 300 ms ✓ |
| Quadro da UI, renderer software, tela cheia 1280×800 | **12,2 ms médio, 15 ms máx** | 60 fps |
| Abrir cartão de palavra (dicionário + FTS + UI) | **35–56 ms** | meta < 100 ms ✓ |
| OCR (ocrs), página A4 a 200 dpi | **~40 s/página** no A53 (~5 s no desktop) | por isso só roda carregando ou a pedido |
| Preparar assets na 1ª execução (copiar 117 MB) | 3,6 s | |

### Memória

| Situação | PSS (dumpsys meminfo) |
|---|---|
| **Lendo (livro traduzido, tradutor descarregado)** | **78 MB** — meta < 150 ✓ |
| Lendo, tradutor carregado (1 worker) | **311–321 MB** |
| Bergamot sozinho, 1 worker (VmHWM, processo isolado) | 290 MB |
| Bergamot, 2 workers | +200 MB por worker extra |

**Desvio da meta (< 300 MB durante a tradução):** no caminho ARM (ruy) o Marian
mantém os pesos em fp32 *e* a versão int8 preparada; o custo é fixo (~200 MB por
worker) e não muda com `workspace`, `mini-batch-words` nem `gemm-precision`
(testado: int8shiftAlphaAll, int8shiftAll, int8, float32 → todos ~290 MB).
Mitigações aplicadas: **1 worker** com < 4 GB de RAM (em vez de núcleos/2), e o
tradutor é **descarregado quando não há nada a traduzir** — a leitura de livros já
traduzidos não paga esse custo. Para ficar abaixo de 300 MB seria preciso trocar de
motor (ex.: CTranslate2 com OPUS-MT int8) — fica como fallback documentado.

### Tamanho do APK: 88 MB

| Item | Descompactado | No APK |
|---|---|---|
| lexicon.sqlite | 68,7 MB | 34,3 MB |
| Modelo en→pt (base-memory) + vocab + shortlist | 36,3 MB | 25,8 MB |
| Modelos OCR (onnx) | 12,2 MB | 12,2 MB |
| libleitor.so (app + Slint + SQLite + ocrs + fontes) | 18,1 MB | 8,6 MB |
| libbergamot_shim.so | 10,2 MB | 3,7 MB |
| libpdfium.so | 6,8 MB | 3,4 MB |
| Java (classes.dex) | 9,6 kB | |

## Decisões tomadas na Fase 0

- **Motor de tradução: Bergamot** (sem fallback necessário). O modelo `tiny` do
  repositório antigo da Mozilla não está mais disponível; usei o `base-memory`
  en→pt publicado no registro de modelos (BLEU 50,4, COMET 0,889 no flores200).
  O formato `intgemm.alphas` carrega e roda no caminho ruy do ARM.
- **UI: Slint com renderer software numa plataforma própria.** O backend Android
  oficial do Slint 1.19 só suporta Skia (não há software nem femtovg no Android).
  Para manter o app leve, implementei `crates/app/src/android/platform.rs`: o
  renderer software do Slint desenha num buffer RGBA e copia só a região suja para o
  `ANativeWindow` (sem GL, sem Skia). Medido: 12 ms por quadro de tela cheia — fluido.
  A comparação "software × femtovg" pedida não é possível no Android com Slint 1.19;
  a alternativa GPU (Skia oficial) acrescentaria ~10 MB de biblioteca sem ganho
  perceptível para um leitor cujo conteúdo é quase todo bitmap.
- **pdfium:** renderizar em bitmap `Gray` sai em branco nesta versão; usamos BGRx +
  `FPDF_GRAYSCALE` e extraímos um canal. Render de região (zoom) usa
  `FPDF_RenderPageBitmap` com origem negativa.
- **Build sem Gradle:** `tools/build-apk.sh` (cargo-ndk → javac → d8 → aapt2 →
  zipalign → apksigner). Java total: 182 linhas, sem AndroidX.

## Validações por fase (no aparelho)

| Fase | Critério | Resultado |
|---|---|---|
| 1 | PDF de 800 páginas sem OOM; virar página < 300 ms | 820 páginas abrem em ~0,1 s; virada ~80 ms ✓ |
| 2 | ≥ 95% no hit-test do corpus | `cargo test -p core-pdf` (uma e duas colunas, hifenização pesada) ✓ |
| 3 | Kill no meio → retoma sem perda | 445 frases antes do `force-stop`, 445 depois, 552 após reabrir ✓ |
| 4 | Cartão < 100 ms | 35–56 ms ✓ |
| 5 | Antes/depois em screenshots | `docs/screens/scan_antes.png`, `scan_depois.png` ✓ |
| 3 | Livro traduz por completo | *Animal Farm* (108 páginas, PDF real do usuário): 100% em ~25 min ✓ |
| 6 | PDF escaneado fica selecionável e traduzido | `scanned.pdf`: OCR → 40 segmentos, toque na palavra abre o cartão ✓ |
