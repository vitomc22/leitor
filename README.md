# Lumina (Leitor)

Leitor de PDF minimalista em **Android nativo (Kotlin + Jetpack Compose)** com motor
nativo Rust via JNI para tradução offline EN→PT (Bergamot), dicionário local
(`lexicon.sqlite`), extração de layout/OCR (`pdfium`, `ocrs`) e revisão espaçada FSRS.

Interface redesenhada com base no protótipo **English Reader UI Redesign (Lumina)** —
sem dashboards ou estatísticas intrusivas:

- **Biblioteca Minimalista**: saudação discreta, cartão *Continuar Lendo* e estante arejada.
  Quando o PDF não possui capa visual real, o app busca automaticamente online
  (Open Library / Google Books, com cache local) ou gera uma capa hardcover editorial
  minimalista no estilo do protótipo.
- **Leitor Zen**: leitura em tela cheia nos modos **PDF Original**, **Editorial EN** e
  **Editorial PT** (1 ou 2 colunas em `Literata`), HUD ocultável, virada de página por
  swipe/bordas, pronúncia/narração TTS nativa e cartão flutuante ao tocar numa palavra.
- **Vocabulário Minimalista**: revisão espaçada FSRS em cartão editorial centralizado
  com citação do livro, áudio e avaliação em 4 níveis (`Repetir`, `Difícil`, `Bom`, `Fácil`).

## Construir e testar

```bash
# Testes Rust (núcleo)
cargo test --workspace --exclude app

# Testes unitários Kotlin/JVM
JAVA_HOME=~/.local/jdk/jdk-17.0.21.1+2 ./android/gradlew -p android testDebugUnitTest

# APK release (compila libleitor.so + Gradle assembleRelease → android/build/leitor.apk)
tools/build-apk.sh release

# Instalar e validar no tablet via ADB
adb install -r android/build/leitor.apk
tools/device-smoke.sh
```
