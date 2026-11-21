# Leitor

Leitor de PDF pessoal para Android (tablet barato), 100% offline, que traduz o livro
inteiro do inglês para português localmente e explica palavras/frases ao toque.
Núcleo e UI em Rust; Java mínimo (182 linhas, sem AndroidX). O manifest **não**
declara `android.permission.INTERNET`.

## Usar

- **Adicionar livro**: botão "+ Adicionar livro" (seletor do sistema) ou "Abrir com…" num PDF.
- **Toque** numa palavra → cartão: classe, lema, 3 traduções, definição, exemplos do
  Tatoeba, ocorrências no próprio livro e a frase atual traduzida.
- **Toque longo** → seleciona a frase e mostra a tradução; arraste para estender
  (com lupa) ou arraste as alças. 2–5 palavras selecionadas tentam expressão do dicionário.
- **Navegação**: ◀ ▶, swipe horizontal, ou toque nas bordas (15%) fora das palavras.
- **Modos**: PDF (padrão), Reflow EN, Reflow PT. **Aa**: contraste, engrossar texto,
  clarear fundo, cortar margens, temas papel/sépia/invertido, tamanho do texto.
- A tradução roda em segundo plano (notificação) se estiver carregando **ou** com
  bateria > 30%; retoma sozinha. Páginas escaneadas: OCR ao carregar ou pelo botão.

## Construir

```bash
tools/build-bergamot.sh android      # libbergamot_shim.so (uma vez)
tools/build-bergamot.sh host         # para testes no desktop
tools/build-apk.sh release           # android/build/leitor.apk
adb install -r android/build/leitor.apk
tools/device-smoke.sh                # teste no aparelho
```

Dependências externas em `../leitor-deps/` (veja `docs/bench.md` para as origens):
pdfium-binaries, bergamot-translator, modelo en→pt da Mozilla, modelos do ocrs e
`lexicon.sqlite` gerado por `tools/lexicon-builder` a partir dos dumps do kaikki.org
(en/pt Wiktionary) e do Tatoeba.

## Testes

`cargo test --workspace --exclude app` (desktop): texto/layout, corpus de PDFs com
gabarito (`tools/make-corpus.py`), golden images, fila retomável, dicionário, OCR.
O crate `app` compila só para Android (o Slint no Linux exige fontconfig-devel);
a lógica de UI testável fica em `crates/ui-logic`.

## Estrutura

`crates/core-text` (palavras, colunas, dehifenização, frases, hit-test) ·
`core-pdf` (pdfium numa thread) · `store` (SQLite+FTS5) · `translate` (FFI Bergamot,
fila) · `lexicon` · `image-fx` · `ocr` · `ui-logic` · `app` (Slint + plataforma
Android própria) · `tools/lexicon-builder`.
Documentos: `docs/device.md`, `docs/bench.md`, `docs/THIRD_PARTY.md`.
