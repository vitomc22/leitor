//! Fila de tradução sobre o banco: retomável (estado por segmento) e com
//! prioridade dinâmica (página atual ±3 primeiro; pedidos urgentes à parte).

use anyhow::{bail, Result};
use store::Store;

use crate::Translator;

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Traduziu `n` segmentos da página.
    Translated { page: u32, n: usize },
    /// Nada pendente.
    Idle,
}

/// Executa um passo: escolhe a página prioritária, traduz um lote e grava.
pub fn step(store: &Store, tr: &dyn Translator, book: i64, around: u32, max_words: usize) -> Result<Step> {
    let page = match store.next_untranslated_page(book, around)? {
        Some(p) => p,
        None => return Ok(Step::Idle),
    };
    let batch = store.untranslated_batch(book, page, max_words)?;
    if batch.is_empty() {
        return Ok(Step::Idle);
    }
    let src: Vec<String> = batch.iter().map(|(_, t)| t.clone()).collect();
    let out = tr.translate(&src)?;
    if out.len() != src.len() {
        bail!("tradutor devolveu {} de {} frases", out.len(), src.len());
    }
    let items: Vec<(i64, String)> = batch.iter().map(|(id, _)| *id).zip(out).collect();
    store.set_translations(&items)?;
    Ok(Step::Translated { page, n: items.len() })
}

/// Traduz já os segmentos pedidos (seleção do usuário) que ainda faltam.
pub fn translate_now(store: &Store, tr: &dyn Translator, seg_ids: &[i64]) -> Result<Vec<(i64, String)>> {
    let mut todo = Vec::new();
    let mut done = Vec::new();
    for id in seg_ids {
        if let Some(s) = store.segment(*id)? {
            match s.text_pt {
                Some(pt) => done.push((*id, pt)),
                None => todo.push((*id, s.text_en)),
            }
        }
    }
    if !todo.is_empty() {
        let out = tr.translate(&todo.iter().map(|(_, t)| t.clone()).collect::<Vec<_>>())?;
        let items: Vec<(i64, String)> = todo.iter().map(|(id, _)| *id).zip(out).collect();
        store.set_translations(&items)?;
        done.extend(items);
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_text::{Kind, Rect, Segment};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Upper(AtomicUsize);
    impl Translator for Upper {
        fn translate(&self, src: &[String]) -> Result<Vec<String>> {
            self.0.fetch_add(src.len(), Ordering::SeqCst);
            Ok(src.iter().map(|s| s.to_uppercase()).collect())
        }
    }

    fn seg(t: &str, para: u32) -> Segment {
        Segment {
            kind: Kind::Text,
            para,
            text: t.into(),
            bbox: Rect::default(),
            spans: vec![],
        }
    }

    fn fill(s: &Store, pages: u32) -> i64 {
        let b = s.add_book("sha", "u", "t", &vec![(1.0, 1.0); pages as usize]).unwrap().0;
        for p in 0..pages {
            let mut v = vec![
                seg(&format!("page {p} first sentence."), 0),
                seg(&format!("page {p} second one."), 1),
            ];
            v.push(Segment {
                kind: Kind::Code,
                ..seg("let x = 1;", 2)
            });
            s.save_page(b, p, &v, false, false).unwrap();
        }
        b
    }

    #[test]
    fn current_page_first_then_forward() {
        let s = Store::open_memory().unwrap();
        let b = fill(&s, 20);
        let tr = Upper(AtomicUsize::new(0));
        let mut order = Vec::new();
        while let Step::Translated { page, .. } = step(&s, &tr, b, 10, 1000).unwrap() {
            order.push(page);
        }
        assert_eq!(&order[..7], &[10, 9, 11, 8, 12, 7, 13]);
        assert_eq!(&order[7..10], &[14, 15, 16]);
        assert_eq!(order.len(), 20);
        // Código não é traduzido.
        assert!(s
            .page_segments(b, 0)
            .unwrap()
            .iter()
            .any(|x| x.kind == Kind::Code && x.text_pt.is_none()));
    }

    #[test]
    fn resumes_after_kill_without_loss_or_rework() {
        let dir = std::env::temp_dir().join(format!("leitor-q-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("db.sqlite");
        let _ = std::fs::remove_file(&path);
        let tr = Upper(AtomicUsize::new(0));
        let b;
        {
            let s = Store::open(&path).unwrap();
            b = fill(&s, 30);
            for _ in 0..7 {
                step(&s, &tr, b, 0, 1000).unwrap();
            }
            // "kill": a conexão some sem nenhuma limpeza.
            std::mem::forget(s);
        }
        let s = Store::open(&path).unwrap();
        let before = s.progress(b).unwrap().segs_done;
        assert_eq!(before, 14);
        while step(&s, &tr, b, 0, 1000).unwrap() != Step::Idle {}
        let p = s.progress(b).unwrap();
        assert_eq!(p.segs_done, p.segs_total);
        assert_eq!(tr.0.load(Ordering::SeqCst), 60, "cada frase traduzida exatamente uma vez");
        let pt = s.page_segments(b, 3).unwrap();
        assert_eq!(pt[0].text_pt.as_deref(), Some("PAGE 3 FIRST SENTENCE."));
    }

    #[test]
    fn urgent_translation() {
        let s = Store::open_memory().unwrap();
        let b = fill(&s, 3);
        let tr = Upper(AtomicUsize::new(0));
        let id = s.page_segments(b, 2).unwrap()[1].id;
        let r = translate_now(&s, &tr, &[id]).unwrap();
        assert_eq!(r[0].1, "PAGE 2 SECOND ONE.");
        // Segunda chamada usa o armazenado.
        translate_now(&s, &tr, &[id]).unwrap();
        assert_eq!(tr.0.load(Ordering::SeqCst), 1);
    }
}
