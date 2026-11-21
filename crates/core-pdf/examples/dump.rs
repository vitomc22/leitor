//! cargo run -p core-pdf --example dump -- <pdf> <página> [chars]
use core_pdf::{analyze::analyze, PdfEngine};
use core_text::LayoutOpts;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let lib = std::env::var("PDFIUM_LIB").unwrap_or("../leitor-deps/pdfium-linux-x64/lib/libpdfium.so".into());
    let e = PdfEngine::start(Some(std::path::Path::new(&lib))).unwrap();
    e.open(1, std::fs::File::open(&a[1]).unwrap()).unwrap();
    let pt = e.extract(1, a[2].parse().unwrap()).unwrap();
    if a.get(3).map(|s| s == "chars").unwrap_or(false) {
        for c in &pt.chars {
            println!("{:?} {:?} {}", c.c, c.bbox, c.size);
        }
        return;
    }
    let an = analyze(&pt, &LayoutOpts::default());
    println!("valid={} figures={}", an.valid_text, an.has_figures);
    for s in an.segments {
        println!("[{} p{}] {}", s.kind.as_str(), s.para, s.text);
    }
}
