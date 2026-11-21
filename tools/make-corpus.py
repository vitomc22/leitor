#!/usr/bin/env python3
"""Gera o corpus de testes em testdata/pdfs/ via PostScript + Ghostscript.

Cada PDF vem com um gabarito <nome>.json com as palavras esperadas e suas
caixas (pontos PDF, origem no topo-esquerdo), usado nos testes de hit-test.

uso: python3 -I tools/make-corpus.py
"""
import json
import os
import random
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "testdata", "pdfs")
AFM_DIR = "/usr/share/fonts/urw-base35"
PROSE = os.path.join(ROOT, "testdata", "text", "prose_en.txt")
PW, PH = 595.0, 842.0
LIG_FI, LIG_FL = "\x01", "\x02"  # marcadores internos de ligadura


def load_afm(name):
    w = {}
    with open(os.path.join(AFM_DIR, name), encoding="latin-1") as f:
        for line in f:
            m = re.match(r"C (-?\d+) ; WX (\d+) ; N (\S+)", line)
            if m and int(m.group(1)) >= 0:
                w[int(m.group(1))] = int(m.group(2))
    return w


AFM = {
    "Times-Roman": load_afm("NimbusRoman-Regular.afm"),
    "Times-Bold": load_afm("NimbusRoman-Bold.afm"),
    "Courier": load_afm("NimbusMonoPS-Regular.afm"),
    "Symbol": load_afm("StandardSymbolsPS.afm"),
}


def codes(text):
    out = []
    for ch in text:
        if ch == LIG_FI:
            out.append(0o256)
        elif ch == LIG_FL:
            out.append(0o257)
        elif ch == "'":
            out.append(0o251)  # quotesingle em StandardEncoding
        else:
            out.append(ord(ch))
    return out


def width(text, font, size):
    m = AFM[font]
    return sum(m.get(c, 500) for c in codes(text)) * size / 1000.0


def ps_str(text, font="Times-Roman"):
    s = []
    for c in codes(text):
        if c in (40, 41, 92) or c < 32 or c > 126:
            s.append("\\%03o" % c)
        else:
            s.append(chr(c))
    return "(" + "".join(s) + ")"


def visible(text):
    return text.replace(LIG_FI, "fi").replace(LIG_FL, "fl")


class Doc:
    def __init__(self):
        self.pages = []  # lista de (ps, words)
        self.ps = []
        self.words = []

    def text(self, x, y, s, font="Times-Roman", size=11, record=None):
        """Desenha `s` com a linha base em y (y do topo)."""
        self.ps.append("/%s findfont %g scalefont setfont %.2f %.2f moveto %s show" % (font, size, x, PH - y, ps_str(s, font)))
        if record is not False:
            self.words.append({"t": record if isinstance(record, str) else visible(s), "x0": round(x, 2),
                               "y0": round(y - 0.72 * size, 2), "x1": round(x + width(s, font, size), 2),
                               "y1": round(y + 0.22 * size, 2), "font": font})

    def raw(self, ps):
        self.ps.append(ps)

    def new_page(self):
        self.pages.append(("\n".join(self.ps), self.words))
        self.ps, self.words = [], []

    def finish(self):
        if self.ps or self.words:
            self.new_page()

    def write(self, name, extra_gs=(), truth=True):
        self.finish()
        ps = ["%!PS-Adobe-3.0", "%%%%Pages: %d" % len(self.pages), "<< /PageSize [%g %g] >> setpagedevice" % (PW, PH)]
        for i, (body, _) in enumerate(self.pages):
            ps += ["%%%%Page: %d %d" % (i + 1, i + 1), body, "showpage"]
        ps.append("%%EOF")
        psf = os.path.join(OUT, name + ".ps")
        with open(psf, "w", encoding="latin-1") as f:
            f.write("\n".join(ps))
        pdf = os.path.join(OUT, name + ".pdf")
        subprocess.run(["gs", "-q", "-dNOPAUSE", "-dBATCH", "-dSAFER", "-sDEVICE=pdfwrite",
                        "-dCompatibilityLevel=1.7", *extra_gs, "-sOutputFile=" + pdf, psf], check=True)
        os.remove(psf)
        truth = {"pages": [{"words": w if truth else []} for _, w in self.pages]}
        with open(os.path.join(OUT, name + ".json"), "w") as f:
            json.dump(truth, f, indent=0)
        print("ok", name, len(self.pages), "páginas")


def flow(doc, paras, x0, width_, y_top, y_bot, size=11, leading=14, hyphenate=False, cols=1, gutter=24,
         indent=18, para_gap=0, ligatures=False, font="Times-Roman", max_pages=None):
    """Distribui parágrafos em colunas e páginas. Retorna o número de páginas."""
    col_w = (width_ - gutter * (cols - 1)) / cols
    col = 0
    y = y_top
    pages = 1
    space = width(" ", font, size)

    def next_line():
        nonlocal y, col, pages
        y += leading
        if y > y_bot:
            col += 1
            y = y_top
            if col >= cols:
                col = 0
                if max_pages and pages >= max_pages:
                    return False
                doc.new_page()
                pages += 1
        return True

    for p in paras:
        words = p.split()
        if ligatures:
            words = [w.replace("fi", LIG_FI).replace("fl", LIG_FL) for w in words]
        x = indent
        line_has = False
        for w in words:
            cx = x0 + col * (col_w + gutter)
            ww = width(w, font, size)
            if x + ww > col_w and line_has:
                done = False
                if hyphenate and len(visible(w)) >= 6 and w.rstrip(".,;:!?\"'").isalpha() and w[0].isalpha():
                    for cut in range(len(w) - 3, 2, -1):
                        a = w[:cut] + "-"
                        if x + width(a, font, size) <= col_w:
                            doc.text(cx + x, y, a, font, size, record=visible(w))
                            first = doc.words[-1]
                            if not next_line():
                                return pages
                            cx = x0 + col * (col_w + gutter)
                            b = w[cut:]
                            doc.text(cx, y, b, font, size, record=False)
                            first["part2"] = {"x0": round(cx, 2), "y0": round(y - 0.72 * size, 2),
                                              "x1": round(cx + width(b, font, size), 2), "y1": round(y + 0.22 * size, 2)}
                            x = width(b, font, size) + space
                            done = True
                            break
                if done:
                    continue
                if not next_line():
                    return pages
                cx = x0 + col * (col_w + gutter)
                x = 0
            doc.text(cx + x, y, w, font, size)
            x += ww + space
            line_has = True
        if not next_line():
            return pages
        y += para_gap
    return pages


def prose():
    with open(PROSE, encoding="utf-8") as f:
        t = f.read()
    t = t.replace("“", '"').replace("”", '"').replace("’", "'").replace("‘", "'")
    t = t.replace("—", " - ").replace("_", "")
    t = t.encode("ascii", "ignore").decode()
    return [p.strip() for p in t.split("\n") if p.strip()]


def main():
    os.makedirs(OUT, exist_ok=True)
    P = prose()

    d = Doc()
    flow(d, P[:30], 72, PW - 144, 90, PH - 72, max_pages=3)
    d.write("one_column")

    d = Doc()
    d.text(72, 70, "Two Column Layout Test Document", "Times-Bold", 16)
    flow(d, P[:40], 56, PW - 112, 110, PH - 60, size=10, leading=12.5, cols=2, para_gap=4, max_pages=3)
    d.write("two_column")

    d = Doc()
    flow(d, P[5:25], 150, 170, 90, PH - 72, hyphenate=True, max_pages=3)
    d.write("hyphen_heavy")

    d = Doc()
    lig = ["The final office staff filed fifty flawless reports about the fluffy flowers.",
           "Scientific findings flourish when officials reflect on difficult conflicts.",
           "A brief affliction of the fifth flight left the field flooded."] * 3
    flow(d, lig, 72, PW - 144, 90, PH - 72, ligatures=True, max_pages=1)
    d.write("ligatures")

    d = Doc()
    y = flow(d, ["The following listing shows a small program written in Rust. It reads a file and prints each line."],
             72, PW - 144, 90, 200, max_pages=1)
    code = ["fn main() -> std::io::Result<()> {", "    let text = std::fs::read_to_string(\"in.txt\")?;",
            "    for (i, line) in text.lines().enumerate() {", "        println!(\"{}: {}\", i + 1, line);",
            "    }", "    Ok(())", "}"]
    for i, ln in enumerate(code):
        x = 90
        for tok in ln.split(" "):
            if tok:
                d.text(x, 150 + i * 13, tok, "Courier", 10)
            x += width(tok + " ", "Courier", 10)
    flow(d, ["After the listing, the prose continues as usual. The program above is short, but it shows error handling."],
         72, PW - 144, 270, 400, max_pages=1)
    d.write("code")

    d = Doc()
    flow(d, ["The energy of the system is described by the equation below. It relates sums and integrals."],
         72, PW - 144, 90, 140, max_pages=1)
    # Símbolos em codificação Symbol: S=Sigma (0x53), ò=integral(0xF2), a=alpha, £=lessequal(0xA3)
    formula = [("E", "Times-Roman"), ("=", "Symbol"), ("\x53", "Symbol"), ("x", "Times-Roman"), ("+", "Symbol"),
               ("\xf2", "Symbol"), ("f(x)dx", "Times-Roman"), ("\xa3", "Symbol"), ("a", "Symbol"), ("b", "Symbol")]
    x = 180
    for tok, font in formula:
        d.text(x, 170, tok, font, 14, record=tok if font != "Symbol" else "?")
        x += width(tok, font, 14) + 6
    flow(d, ["Here the sum runs over all particles. The bound holds for every choice of parameters."],
         72, PW - 144, 210, 300, max_pages=1)
    d.write("formulas")

    d = Doc()
    flow(d, ["Table 1 lists the results of the experiment. Each row is one trial."], 72, PW - 144, 90, 120, max_pages=1)
    rows = [["Trial", "Speed", "Result"], ["One", "12.5", "passed"], ["Two", "13.1", "failed"], ["Three", "11.9", "passed"]]
    for r, row in enumerate(rows):
        for c, cell in enumerate(row):
            d.text(100 + c * 130, 150 + r * 20, cell, "Times-Bold" if r == 0 else "Times-Roman", 11)
    for r in range(len(rows) + 1):
        d.raw("0.5 setlinewidth 95 %.2f moveto 485 %.2f lineto stroke" % (PH - (136 + r * 20), PH - (136 + r * 20)))
    d.write("table")

    # Fonte Type3 sem ToUnicode e com códigos embaralhados.
    d = Doc()
    enc = " ".join("Encoding %d /g%d put" % (i, i) for i in range(128, 251))
    d.raw("/T3Font 8 dict dup begin /FontType 3 def /FontMatrix [0.001 0 0 0.001 0 0] def "
          "/FontBBox [0 0 500 700] def /Encoding 256 array def 0 1 255 {Encoding exch /.notdef put} for "
          + enc + " /BuildChar {pop pop 500 0 0 0 450 650 setcachedevice 50 0 moveto 400 0 rlineto "
          "0 600 rlineto -400 0 rlineto closepath fill} def end definefont pop")
    random.seed(7)
    y = 90
    for p in P[:6]:
        for line in [p[i:i + 70] for i in range(0, min(len(p), 280), 70)]:
            enc = "".join("\\%03o" % (128 + (ord(c) * 7) % 120) for c in line)
            d.raw("/T3Font findfont 11 scalefont setfont 72 %.2f moveto (%s) show" % (PH - y, enc))
            y += 14
        y += 6
    d.write("no_tounicode")

    # Página "escaneada": rasteriza one_column p1, suja o fundo e embute como imagem.
    tmp = os.path.join(OUT, "_scan.pgm")
    subprocess.run(["gs", "-q", "-dNOPAUSE", "-dBATCH", "-dSAFER", "-sDEVICE=pgmraw", "-r150", "-dFirstPage=1",
                    "-dLastPage=1", "-sOutputFile=" + tmp, os.path.join(OUT, "one_column.pdf")], check=True)
    with open(tmp, "rb") as f:
        data = f.read()
    os.remove(tmp)
    toks, pos = [], 0
    while len(toks) < 4:  # P5, largura, altura, maxval (pula comentários)
        while data[pos:pos + 1].isspace():
            pos += 1
        if data[pos:pos + 1] == b"#":
            pos = data.index(b"\n", pos) + 1
            continue
        end = pos
        while not data[end:end + 1].isspace():
            end += 1
        toks.append(data[pos:end])
        pos = end
    pos += 1
    w_, h_ = int(toks[1]), int(toks[2])
    px = bytearray(data[pos: pos + w_ * h_])
    random.seed(1)
    for i in range(len(px)):
        v = px[i]
        if v > 200:
            px[i] = 205 + random.randint(-12, 12)  # papel acinzentado com ruído
        else:
            px[i] = min(255, v + 40)  # tinta desbotada
    d = Doc()
    d.raw("gsave 0 0 translate %g %g scale %d %d 8 [%d 0 0 -%d 0 %d] currentfile /ASCIIHexDecode filter image\n%s>\ngrestore"
          % (PW, PH, w_, h_, w_, h_, h_, px.hex()))
    d.words = json.load(open(os.path.join(OUT, "one_column.json")))["pages"][0]["words"]
    d.write("scanned")

    d = Doc()
    big = (P * 400)
    n = flow(d, big, 72, PW - 144, 72, PH - 60, size=10, leading=12, max_pages=820)
    d.write("big_800", truth=False)

    d = Doc()
    flow(d, P[:3], 72, PW - 144, 90, PH - 72, max_pages=1)
    d.write("password", extra_gs=["-sOwnerPassword=dono", "-sUserPassword=senha"])


if __name__ == "__main__":
    sys.exit(main())
