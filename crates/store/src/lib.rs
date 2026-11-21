//! Banco local (SQLite + FTS5): livros, páginas, segmentos e traduções.
//! Cada thread abre sua própria conexão (WAL permite leitura concorrente).

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use core_text::{blob, Kind, Rect, Segment, Span};
use rusqlite::{params, Connection, OptionalExtension};

const MIGRATIONS: &[&str] = &[
    // v1
    r#"
    CREATE TABLE books(
        id INTEGER PRIMARY KEY,
        sha256 TEXT UNIQUE NOT NULL,
        uri TEXT NOT NULL,
        title TEXT NOT NULL,
        page_count INTEGER NOT NULL,
        added_at INTEGER NOT NULL,
        status TEXT NOT NULL DEFAULT 'preparing',
        last_page INTEGER NOT NULL DEFAULT 0,
        view_mode TEXT NOT NULL DEFAULT 'pdf',
        cover BLOB,
        crop BLOB
    );
    CREATE TABLE pages(
        book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
        page_no INTEGER NOT NULL,
        text_state TEXT NOT NULL DEFAULT 'pending',
        needs_ocr INTEGER NOT NULL DEFAULT 0,
        has_figures INTEGER NOT NULL DEFAULT 0,
        width REAL NOT NULL DEFAULT 0,
        height REAL NOT NULL DEFAULT 0,
        PRIMARY KEY(book_id, page_no)
    ) WITHOUT ROWID;
    CREATE TABLE segments(
        id INTEGER PRIMARY KEY,
        book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
        page_no INTEGER NOT NULL,
        idx INTEGER NOT NULL,
        para INTEGER NOT NULL,
        kind TEXT NOT NULL,
        text_en TEXT NOT NULL,
        text_pt TEXT,
        bbox BLOB NOT NULL,
        bboxes BLOB NOT NULL
    );
    CREATE INDEX seg_page ON segments(book_id, page_no, idx);
    CREATE INDEX seg_todo ON segments(book_id, page_no, idx) WHERE text_pt IS NULL AND kind = 'text';
    CREATE VIRTUAL TABLE seg_fts USING fts5(text_en, content='segments', content_rowid='id', tokenize='unicode61');
    CREATE TRIGGER seg_ai AFTER INSERT ON segments BEGIN
        INSERT INTO seg_fts(rowid, text_en) VALUES (new.id, new.text_en);
    END;
    CREATE TRIGGER seg_ad AFTER DELETE ON segments BEGIN
        INSERT INTO seg_fts(seg_fts, rowid, text_en) VALUES ('delete', old.id, old.text_en);
    END;
    "#,
    // v2: origem do texto da página (pdf|ocr) e reanálise com o novo layout
    // (capitulares). Traduções de frases idênticas são preservadas em save_page.
    r#"
    ALTER TABLE pages ADD COLUMN source TEXT NOT NULL DEFAULT 'pdf';
    UPDATE pages SET text_state = 'pending' WHERE text_state = 'done' AND has_figures = 0;
    UPDATE books SET status = 'preparing';
    "#,
];

pub struct Store {
    pub conn: Connection,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Book {
    pub id: i64,
    pub sha256: String,
    pub uri: String,
    pub title: String,
    pub page_count: u32,
    pub status: String,
    pub last_page: u32,
    pub view_mode: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub pages_total: u32,
    pub pages_done: u32,
    pub segs_total: u32,
    pub segs_done: u32,
    pub ocr_pending: u32,
}

impl Progress {
    /// Fração geral (extração pesa 10%, tradução 90%).
    pub fn fraction(&self) -> f32 {
        let pe = if self.pages_total == 0 {
            1.0
        } else {
            self.pages_done as f32 / self.pages_total as f32
        };
        let tr = if self.segs_total == 0 {
            pe
        } else {
            self.segs_done as f32 / self.segs_total as f32
        };
        (0.1 * pe + 0.9 * tr * pe).min(1.0)
    }
}

#[derive(Clone, Debug)]
pub struct SegRow {
    pub id: i64,
    pub page_no: u32,
    pub idx: u32,
    pub para: u32,
    pub kind: Kind,
    pub text_en: String,
    pub text_pt: Option<String>,
    pub bbox: Rect,
    pub spans: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageState {
    Pending,
    Done,
    NeedsOcr,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn rect_blob(r: &Rect) -> Vec<u8> {
    [r.x0, r.y0, r.x1, r.y1].iter().flat_map(|f| f.to_le_bytes()).collect()
}

fn blob_rect(b: &[u8]) -> Rect {
    if b.len() < 16 {
        return Rect::default();
    }
    let f = |i: usize| f32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    Rect::new(f(0), f(4), f(8), f(12))
}

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Store> {
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;")?;
        // Migração atômica: várias threads podem abrir o banco ao mesmo tempo.
        conn.execute_batch("BEGIN IMMEDIATE")?;
        let res = (|| -> Result<()> {
            let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            for (i, m) in MIGRATIONS.iter().enumerate().skip(v as usize) {
                conn.execute_batch(m)?;
                conn.execute_batch(&format!("PRAGMA user_version = {}", i + 1))?;
            }
            Ok(())
        })();
        match res {
            Ok(()) => conn.execute_batch("COMMIT")?,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                return Err(e);
            }
        }
        Ok(Store { conn })
    }

    /// Insere o livro (ou devolve o existente com o mesmo sha256).
    /// Retorna (id, já_existia).
    pub fn add_book(&self, sha256: &str, uri: &str, title: &str, sizes: &[(f32, f32)]) -> Result<(i64, bool)> {
        if let Some(id) = self
            .conn
            .query_row("SELECT id FROM books WHERE sha256 = ?", [sha256], |r| r.get::<_, i64>(0))
            .optional()?
        {
            self.conn.execute("UPDATE books SET uri = ? WHERE id = ?", params![uri, id])?;
            return Ok((id, true));
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO books(sha256, uri, title, page_count, added_at) VALUES (?, ?, ?, ?, ?)",
            params![sha256, uri, title, sizes.len() as i64, now()],
        )?;
        let id = tx.last_insert_rowid();
        {
            let mut st = tx.prepare("INSERT INTO pages(book_id, page_no, width, height) VALUES (?, ?, ?, ?)")?;
            for (i, (w, h)) in sizes.iter().enumerate() {
                st.execute(params![id, i as i64, *w as f64, *h as f64])?;
            }
        }
        tx.commit()?;
        Ok((id, false))
    }

    fn book_from_row(r: &rusqlite::Row) -> rusqlite::Result<Book> {
        Ok(Book {
            id: r.get(0)?,
            sha256: r.get(1)?,
            uri: r.get(2)?,
            title: r.get(3)?,
            page_count: r.get::<_, i64>(4)? as u32,
            status: r.get(5)?,
            last_page: r.get::<_, i64>(6)? as u32,
            view_mode: r.get(7)?,
        })
    }

    const BOOK_COLS: &'static str = "id, sha256, uri, title, page_count, status, last_page, view_mode";

    pub fn books(&self) -> Result<Vec<Book>> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {} FROM books ORDER BY added_at DESC, id DESC", Self::BOOK_COLS))?;
        let v = st.query_map([], Self::book_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn book(&self, id: i64) -> Result<Option<Book>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {} FROM books WHERE id = ?", Self::BOOK_COLS),
                [id],
                Self::book_from_row,
            )
            .optional()?)
    }

    pub fn delete_book(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM books WHERE id = ?", [id])?;
        Ok(())
    }

    pub fn set_last_page(&self, id: i64, page: u32) -> Result<()> {
        self.conn
            .execute("UPDATE books SET last_page = ? WHERE id = ?", params![page as i64, id])?;
        Ok(())
    }

    pub fn set_view_mode(&self, id: i64, mode: &str) -> Result<()> {
        self.conn
            .execute("UPDATE books SET view_mode = ? WHERE id = ?", params![mode, id])?;
        Ok(())
    }

    pub fn set_status(&self, id: i64, status: &str) -> Result<()> {
        self.conn.execute("UPDATE books SET status = ? WHERE id = ?", params![status, id])?;
        Ok(())
    }

    pub fn set_cover(&self, id: i64, cover: &[u8]) -> Result<()> {
        self.conn.execute("UPDATE books SET cover = ? WHERE id = ?", params![cover, id])?;
        Ok(())
    }

    pub fn cover(&self, id: i64) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn
            .query_row("SELECT cover FROM books WHERE id = ?", [id], |r| r.get(0))
            .optional()?
            .flatten())
    }

    pub fn set_crop(&self, id: i64, r: &Rect) -> Result<()> {
        self.conn
            .execute("UPDATE books SET crop = ? WHERE id = ?", params![rect_blob(r), id])?;
        Ok(())
    }

    pub fn crop(&self, id: i64) -> Result<Option<Rect>> {
        let b: Option<Option<Vec<u8>>> = self
            .conn
            .query_row("SELECT crop FROM books WHERE id = ?", [id], |r| r.get(0))
            .optional()?;
        Ok(b.flatten().map(|b| blob_rect(&b)))
    }

    pub fn page_size(&self, book: i64, page: u32) -> Result<(f32, f32)> {
        Ok(self.conn.query_row(
            "SELECT width, height FROM pages WHERE book_id = ? AND page_no = ?",
            params![book, page as i64],
            |r| Ok((r.get::<_, f64>(0)? as f32, r.get::<_, f64>(1)? as f32)),
        )?)
    }

    pub fn page_state(&self, book: i64, page: u32) -> Result<PageState> {
        let s: String = self.conn.query_row(
            "SELECT text_state FROM pages WHERE book_id = ? AND page_no = ?",
            params![book, page as i64],
            |r| r.get(0),
        )?;
        Ok(match s.as_str() {
            "done" => PageState::Done,
            "ocr" => PageState::NeedsOcr,
            _ => PageState::Pending,
        })
    }

    pub fn page_has_figures(&self, book: i64, page: u32) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT has_figures FROM pages WHERE book_id = ? AND page_no = ?",
            params![book, page as i64],
            |r| r.get::<_, i64>(0),
        )? != 0)
    }

    /// Próxima página a extrair: a atual e vizinhas primeiro, depois em ordem.
    pub fn next_pending_page(&self, book: i64, around: u32) -> Result<Option<u32>> {
        let near = self
            .conn
            .query_row(
                "SELECT page_no FROM pages WHERE book_id = ?1 AND text_state = 'pending'
                 AND page_no BETWEEN ?2 - 3 AND ?2 + 3 ORDER BY abs(page_no - ?2), page_no LIMIT 1",
                params![book, around as i64],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        if let Some(p) = near {
            return Ok(Some(p as u32));
        }
        Ok(self
            .conn
            .query_row(
                "SELECT page_no FROM pages WHERE book_id = ? AND text_state = 'pending' ORDER BY page_no LIMIT 1",
                [book],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .map(|p| p as u32))
    }

    /// Próxima página marcada para OCR.
    pub fn next_ocr_page(&self, book: i64) -> Result<Option<u32>> {
        Ok(self
            .conn
            .query_row(
                "SELECT page_no FROM pages WHERE book_id = ? AND text_state = 'ocr' ORDER BY page_no LIMIT 1",
                [book],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .map(|p| p as u32))
    }

    /// Grava a análise de uma página (substitui segmentos anteriores).
    pub fn save_page(&self, book: i64, page: u32, segs: &[Segment], needs_ocr: bool, has_figures: bool) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        // Reaproveita traduções de frases que não mudaram (reanálise).
        let mut old: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        {
            let mut st = tx.prepare("SELECT text_en, text_pt FROM segments WHERE book_id = ? AND page_no = ? AND text_pt IS NOT NULL")?;
            for r in st.query_map(params![book, page as i64], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
                let (en, pt) = r?;
                old.insert(en, pt);
            }
        }
        tx.execute("DELETE FROM segments WHERE book_id = ? AND page_no = ?", params![book, page as i64])?;
        {
            let mut st = tx.prepare(
                "INSERT INTO segments(book_id, page_no, idx, para, kind, text_en, bbox, bboxes, text_pt) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )?;
            for (i, s) in segs.iter().enumerate() {
                st.execute(params![
                    book,
                    page as i64,
                    i as i64,
                    s.para as i64,
                    s.kind.as_str(),
                    s.text,
                    rect_blob(&s.bbox),
                    blob::encode(&s.spans),
                    old.get(&s.text)
                ])?;
            }
        }
        let state = if needs_ocr { "ocr" } else { "done" };
        tx.execute(
            "UPDATE pages SET text_state = ?, needs_ocr = ?, has_figures = ? WHERE book_id = ? AND page_no = ?",
            params![state, needs_ocr as i64, has_figures as i64, book, page as i64],
        )?;
        tx.commit()?;
        Ok(())
    }

    fn seg_from_row(r: &rusqlite::Row) -> rusqlite::Result<SegRow> {
        let bbox: Vec<u8> = r.get(7)?;
        let spans: Vec<u8> = r.get(8)?;
        Ok(SegRow {
            id: r.get(0)?,
            page_no: r.get::<_, i64>(1)? as u32,
            idx: r.get::<_, i64>(2)? as u32,
            para: r.get::<_, i64>(3)? as u32,
            kind: Kind::parse(&r.get::<_, String>(4)?),
            text_en: r.get(5)?,
            text_pt: r.get(6)?,
            bbox: blob_rect(&bbox),
            spans: blob::decode(&spans),
        })
    }

    const SEG_COLS: &'static str = "id, page_no, idx, para, kind, text_en, text_pt, bbox, bboxes";

    pub fn page_segments(&self, book: i64, page: u32) -> Result<Vec<SegRow>> {
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT {} FROM segments WHERE book_id = ? AND page_no = ? ORDER BY idx",
            Self::SEG_COLS
        ))?;
        let v = st
            .query_map(params![book, page as i64], Self::seg_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn segment(&self, id: i64) -> Result<Option<SegRow>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {} FROM segments WHERE id = ?", Self::SEG_COLS),
                [id],
                Self::seg_from_row,
            )
            .optional()?)
    }

    /// Página com texto ainda não traduzido, por prioridade: atual ±3, depois
    /// da atual em diante, depois o restante.
    pub fn next_untranslated_page(&self, book: i64, around: u32) -> Result<Option<u32>> {
        let q = |sql: &str| -> Result<Option<u32>> {
            Ok(self
                .conn
                .query_row(sql, params![book, around as i64], |r| r.get::<_, i64>(0))
                .optional()?
                .map(|p| p as u32))
        };
        if let Some(p) = q(
            "SELECT page_no FROM segments WHERE book_id = ?1 AND text_pt IS NULL AND kind = 'text'
                            AND page_no BETWEEN ?2 - 3 AND ?2 + 3 ORDER BY abs(page_no - ?2), page_no LIMIT 1",
        )? {
            return Ok(Some(p));
        }
        if let Some(p) = q(
            "SELECT page_no FROM segments WHERE book_id = ?1 AND text_pt IS NULL AND kind = 'text'
                            AND page_no >= ?2 ORDER BY page_no LIMIT 1",
        )? {
            return Ok(Some(p));
        }
        q(
            "SELECT page_no FROM segments WHERE book_id = ?1 AND text_pt IS NULL AND kind = 'text' AND ?2 >= 0
           ORDER BY page_no LIMIT 1",
        )
    }

    /// Lote de segmentos não traduzidos da página, respeitando parágrafos,
    /// até ~`max_words` palavras.
    pub fn untranslated_batch(&self, book: i64, page: u32, max_words: usize) -> Result<Vec<(i64, String)>> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, para, text_en FROM segments WHERE book_id = ? AND page_no = ? AND text_pt IS NULL AND kind = 'text' ORDER BY idx",
        )?;
        let rows = st
            .query_map(params![book, page as i64], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::new();
        let mut words = 0;
        let mut last_para = None;
        for (id, para, t) in rows {
            if words >= max_words && last_para != Some(para) {
                break;
            }
            if words >= 2 * max_words {
                break;
            }
            words += t.split_whitespace().count();
            last_para = Some(para);
            out.push((id, t));
        }
        Ok(out)
    }

    pub fn set_translations(&self, items: &[(i64, String)]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut st = tx.prepare_cached("UPDATE segments SET text_pt = ? WHERE id = ?")?;
            for (id, pt) in items {
                st.execute(params![pt, id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn progress(&self, book: i64) -> Result<Progress> {
        let (pt, pd, ocr): (i64, i64, i64) = self.conn.query_row(
            "SELECT count(*), sum(text_state != 'pending'), sum(text_state = 'ocr') FROM pages WHERE book_id = ?",
            [book],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                    r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                ))
            },
        )?;
        let (st, sd): (i64, i64) = self.conn.query_row(
            "SELECT count(*), count(text_pt) FROM segments WHERE book_id = ? AND kind = 'text'",
            [book],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(Progress {
            pages_total: pt as u32,
            pages_done: pd as u32,
            segs_total: st as u32,
            segs_done: sd as u32,
            ocr_pending: ocr as u32,
        })
    }

    /// Livros com segmentos de texto ainda sem tradução (mais antigos primeiro).
    pub fn books_with_untranslated(&self) -> Result<Vec<i64>> {
        let mut st = self.conn.prepare_cached(
            "SELECT b.id FROM books b WHERE EXISTS (SELECT 1 FROM segments s WHERE s.book_id = b.id AND s.text_pt IS NULL AND s.kind = 'text') ORDER BY b.added_at, b.id",
        )?;
        let v = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
        Ok(v)
    }

    /// Ocorrências de uma palavra no livro (FTS5), excluindo um segmento.
    pub fn occurrences(&self, book: i64, word: &str, exclude: i64, limit: usize) -> Result<Vec<SegRow>> {
        let w: String = word.chars().filter(|c| c.is_alphanumeric() || *c == '\'').collect();
        if w.is_empty() {
            return Ok(Vec::new());
        }
        let q = format!("\"{}\"", w.replace('"', ""));
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT {} FROM segments WHERE id IN (SELECT rowid FROM seg_fts WHERE seg_fts MATCH ?1 LIMIT 300)
             AND book_id = ?2 AND id != ?3 AND kind = 'text' ORDER BY length(text_en) LIMIT ?4",
            Self::SEG_COLS
                .split(", ")
                .map(|c| format!("segments.{c}"))
                .collect::<Vec<_>>()
                .join(", ")
        ))?;
        let v = st
            .query_map(params![q, book, exclude, limit as i64], Self::seg_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_text::{Kind, Segment, Span};

    fn seg(text: &str, para: u32) -> Segment {
        Segment {
            kind: Kind::Text,
            para,
            text: text.into(),
            bbox: Rect::new(0.0, 0.0, 10.0, 10.0),
            spans: vec![Span {
                start: 0,
                end: 3,
                bbox: Rect::new(0.0, 0.0, 3.0, 10.0),
            }],
        }
    }

    fn book(s: &Store, pages: usize) -> i64 {
        s.add_book("abc", "content://x", "Livro", &vec![(595.0, 842.0); pages]).unwrap().0
    }

    #[test]
    fn concurrent_open_migrates_once() {
        let p = std::env::temp_dir().join(format!("leitor-mig-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let hs: Vec<_> = (0..6)
            .map(|_| {
                let p = p.clone();
                std::thread::spawn(move || Store::open(&p).map(|_| ()))
            })
            .collect();
        for h in hs {
            h.join().unwrap().unwrap();
        }
    }

    #[test]
    fn reanalysis_keeps_unchanged_translations() {
        let s = Store::open_memory().unwrap();
        let b = book(&s, 1);
        s.save_page(b, 0, &[seg("Same sentence.", 0), seg("r.", 1)], false, false).unwrap();
        let ids: Vec<(i64, String)> = s
            .page_segments(b, 0)
            .unwrap()
            .iter()
            .map(|x| (x.id, format!("pt:{}", x.text_en)))
            .collect();
        s.set_translations(&ids).unwrap();
        s.save_page(b, 0, &[seg("Same sentence.", 0), seg("Mr. Jones.", 1)], false, false)
            .unwrap();
        let v = s.page_segments(b, 0).unwrap();
        assert_eq!(v[0].text_pt.as_deref(), Some("pt:Same sentence."));
        assert_eq!(v[1].text_pt, None);
    }

    #[test]
    fn dedupe_by_sha() {
        let s = Store::open_memory().unwrap();
        let (a, e1) = s.add_book("h", "u1", "T", &[(1.0, 1.0)]).unwrap();
        let (b, e2) = s.add_book("h", "u2", "T", &[(1.0, 1.0)]).unwrap();
        assert_eq!(a, b);
        assert!(!e1 && e2);
        assert_eq!(s.book(a).unwrap().unwrap().uri, "u2");
    }

    #[test]
    fn pending_page_priority() {
        let s = Store::open_memory().unwrap();
        let b = book(&s, 20);
        assert_eq!(s.next_pending_page(b, 10).unwrap(), Some(10));
        s.save_page(b, 10, &[], false, false).unwrap();
        assert_eq!(s.next_pending_page(b, 10).unwrap(), Some(9));
        for p in 7..=13 {
            s.save_page(b, p, &[], false, false).unwrap();
        }
        assert_eq!(s.next_pending_page(b, 10).unwrap(), Some(0));
    }

    #[test]
    fn segments_roundtrip_and_fts() {
        let s = Store::open_memory().unwrap();
        let b = book(&s, 2);
        s.save_page(b, 0, &[seg("The running man.", 0), seg("A man ran home.", 1)], false, false)
            .unwrap();
        let v = s.page_segments(b, 0).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].spans.len(), 1);
        let occ = s.occurrences(b, "man", v[0].id, 3).unwrap();
        assert_eq!(occ.len(), 1);
        assert_eq!(occ[0].text_en, "A man ran home.");
        // Regravar a página substitui (e o FTS acompanha).
        s.save_page(b, 0, &[seg("Nothing here.", 0)], false, false).unwrap();
        assert!(s.occurrences(b, "man", 0, 3).unwrap().is_empty());
    }

    #[test]
    fn translation_order_and_progress() {
        let s = Store::open_memory().unwrap();
        let b = book(&s, 10);
        for p in 0..10 {
            s.save_page(b, p, &[seg("One two three.", 0), seg("Four five.", 1)], false, false)
                .unwrap();
        }
        assert_eq!(s.next_untranslated_page(b, 5).unwrap(), Some(5));
        let batch = s.untranslated_batch(b, 5, 3).unwrap();
        assert_eq!(batch.len(), 1, "respeita o limite por parágrafo");
        s.set_translations(&batch.iter().map(|(id, _)| (*id, "x".to_string())).collect::<Vec<_>>())
            .unwrap();
        let p = s.progress(b).unwrap();
        assert_eq!((p.segs_done, p.segs_total, p.pages_done), (1, 20, 10));
    }
}
