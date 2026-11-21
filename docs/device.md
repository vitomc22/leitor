# Aparelho-alvo

Coletado via `adb` em 2026-11-21.

| Campo | Valor |
|---|---|
| Serial / modelo | `ZB10SPRO15250015122SN` — incar ZB10S (ZB10SPRO) |
| Android | 15 (API **35**) |
| Kernel | 6.1.99-android14 aarch64 |
| ABI | `arm64-v8a` (abilist32 **vazio** → userspace só 64-bit) |
| `ro.config.low_ram` | `false` |
| SoC | Rockchip **RK3562** (`ro.board.platform=rk3562`) |
| CPU | 4× ARM Cortex-A53 (part `0xd03`), até 2,016 GHz |
| Features | `fp asimd aes pmull sha1 sha2 crc32` — **sem `asimddp` (dotprod)**, sem fp16 |
| RAM | 2,87 GiB (MemTotal 3 008 584 kB; ~1,3 GB disponível em repouso) |
| Heap Dalvik | growthlimit 320m / heapsize 640m |
| Tela | 1280×800, densidade 180 (≈150 dpi físico), 60 Hz |
| GPU | ARM Mali (RK3562 → Mali-G52 2EE), OpenGL ES 3.2, Vulkan; HWUI usa `skiavk` |
| Armazenamento `/data` | 23 G, 14 G livres |
| Bateria | 5 516 mAh, 84% no momento da coleta, carregando via USB |

## Decisões derivadas

| Dado | Decisão |
|---|---|
| API 35 | `minSdk = 35`, `targetSdk = 35`, `compileSdk = 35` |
| só arm64 | Build **só `arm64-v8a`** (`aarch64-linux-android`) |
| RAM ≈ 2,87 GB | Cache de bitmaps = `min(64 MB, 2 938 MB/24 ≈ 122 MB)` = **64 MB** |
| RAM < 3 GB, 4 núcleos | Threads de tradução = `max(1, 4/2)` = **2** |
| 1280×800 @ 180 dpi | 1 dp = 1,125 px. Alvo de toque 56 dp ≈ **63 px**. Raio de snap 6 mm ≈ **36 px**. Tile 512 px; página A4 em largura cheia (portrait 800 px) ≈ 97 dpi de render, em paisagem (1280 px) ≈ 155 dpi |
| `low_ram=false` | Pré-render da próxima página **ligado**; cache de páginas pelo orçamento de 64 MB |
| A53 sem dotprod | GEMM int8 do ruy usa caminho NEON sem `sdot` (mais lento). **Risco alto para a meta de 40 palavras/s** — medir na Fase 0 |
| Mali-G52 + GLES 3.2 | femtovg viável; comparar com renderer software na Fase 0 |
