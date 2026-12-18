use crate::core::vault::CatalogChapter;
use anyhow::{bail, Context, Result};
use lopdf::{Document, Object, ObjectId};
use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, Weak};
use tokio::sync::{Mutex, OwnedMutexGuard};

/// Sequential page creation and replacement within a volume. Different books
/// are independent. Keep locks only while there are active readers or writers.
#[derive(Default)]
pub(super) struct BookJobs(Mutex<HashMap<String, Weak<Mutex<()>>>>);

// Previews are disposable. Work only in the locked volume's own directory,
// on writes, leaving hot page reads and the original PDF untouched.
const PAGE_LIMIT: usize = 32;
const BYTE_LIMIT: u64 = 64 * 1024 * 1024;

pub(super) fn cache_page(dir: &Path, page: u32, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() as u64 > BYTE_LIMIT {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    if fs::symlink_metadata(dir)?.is_symlink() {
        return Ok(());
    }
    let dest = dir.join(format!("p{page}.pdf"));
    let tmp = dir.join(format!("p{page}-{:016x}.tmp", rand::random::<u64>()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)?;
    let written = file.write_all(bytes);
    drop(file);
    if let Err(error) = written.and_then(|_| fs::rename(&tmp, &dest)) {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    prune(dir, &dest, PAGE_LIMIT, BYTE_LIMIT)
}

fn prune(dir: &Path, current: &Path, max_pages: usize, max_bytes: u64) -> io::Result<()> {
    let mut entries = Vec::new();
    let mut total = 0u64;
    for entry in fs::read_dir(dir)?.flatten() {
        let name = entry.file_name();
        let Some(number) = name
            .to_str()
            .and_then(|s| s.strip_prefix('p'))
            .and_then(|s| s.strip_suffix(".pdf"))
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        if number == 0 || name.to_str() != Some(&format!("p{number}.pdf")) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        total = total.saturating_add(meta.len());
        entries.push((
            entry.path() == current,
            meta.modified().ok(),
            entry.path(),
            meta.len(),
        ));
    }
    if entries.len() <= max_pages && total <= max_bytes {
        return Ok(());
    }
    entries.sort_unstable();
    let mut count = entries.len();
    for (protected, _, path, len) in entries {
        if protected || (count <= max_pages && total <= max_bytes) {
            break;
        }
        if fs::remove_file(path).is_ok() {
            count -= 1;
            total = total.saturating_sub(len);
        }
    }
    Ok(())
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    #[test]
    fn evicts_only_page_slices_and_keeps_the_just_rendered_page() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        for name in ["source.pdf", "p01.pdf", "p0.pdf", "p1.tmp", "preview.pdf"] {
            fs::write(dir.join(name), b"keep").unwrap();
        }
        for page in 1..=35 {
            cache_page(dir, page, b"%PDF-page").unwrap();
        }
        assert_eq!(fs::read_dir(dir).unwrap().count(), PAGE_LIMIT + 5);
        let current = dir.join("p35.pdf");
        prune(dir, &current, 10, 9).unwrap();
        assert_eq!(fs::read(&current).unwrap(), b"%PDF-page");
        assert_eq!(fs::read_dir(dir).unwrap().count(), 6);
        assert_eq!(fs::read(dir.join("source.pdf")).unwrap(), b"keep");
    }
}

impl BookJobs {
    pub async fn lock(&self, slug: &str) -> OwnedMutexGuard<()> {
        let book = {
            let mut active = self.0.lock().await;
            active.retain(|_, job| job.strong_count() != 0);
            let entry = active.entry(slug.to_owned()).or_default();
            entry.upgrade().unwrap_or_else(|| {
                let lock = Arc::new(Mutex::new(()));
                *entry = Arc::downgrade(&lock);
                lock
            })
        };
        book.lock_owned().await
    }
}

#[derive(Debug, Clone)]
pub struct PdfInspection {
    pub title: String,
    pub page_count: u32,
    pub chapters: Vec<CatalogChapter>,
}

pub fn inspect_pdf(path: &Path, fallback_title: &str) -> Result<PdfInspection> {
    let doc =
        Document::load(path).with_context(|| format!("failed to load PDF {}", path.display()))?;
    let pages = doc.get_pages();
    let page_count = pages.len() as u32;
    if page_count == 0 {
        bail!("PDF contains 0 pages");
    }

    // Reverse lookup ObjectId -> 1-based page number
    let mut id_to_page: HashMap<ObjectId, u32> = HashMap::new();
    for (pnum, oid) in &pages {
        id_to_page.insert(*oid, *pnum);
    }

    let title = extract_pdf_title(&doc)
        .map(|s| sanitize_catalog_text(&s))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| sanitize_catalog_text(fallback_title));
    let chapters = extract_outline_chapters(&doc, &id_to_page, page_count);

    Ok(PdfInspection {
        title,
        page_count,
        chapters,
    })
}

pub(super) fn sanitize_catalog_text(s: &str) -> String {
    s.replace('|', "/")
        .replace(['\r', '\n', '\t'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn slice_pdf_pages(path: &Path, start_page: u32, end_page: u32) -> Result<Vec<u8>> {
    let mut doc =
        Document::load(path).with_context(|| format!("failed to load PDF {}", path.display()))?;
    let total = doc.get_pages().len() as u32;
    if total == 0 || start_page == 0 || start_page > end_page || start_page > total {
        bail!("invalid page range {start_page}..={end_page} for PDF with {total} pages");
    }
    let clamped_end = end_page.min(total);
    let to_delete: Vec<u32> = (1..=total)
        .filter(|p| *p < start_page || *p > clamped_end)
        .collect();

    if !to_delete.is_empty() {
        doc.delete_pages(&to_delete);
        doc.prune_objects();
        doc.renumber_objects();
    }

    let mut buf = Vec::new();
    doc.save_to(&mut buf)?;
    Ok(buf)
}

fn extract_pdf_title(doc: &Document) -> Option<String> {
    let info_ref = doc.trailer.get(b"Info").ok()?.as_reference().ok()?;
    let info_dict = doc.get_dictionary(info_ref).ok()?;
    let title_obj = info_dict.get(b"Title").ok()?;
    decode_pdf_text(title_obj).filter(|s| !s.trim().is_empty())
}

fn extract_outline_chapters(
    doc: &Document,
    id_to_page: &HashMap<ObjectId, u32>,
    page_count: u32,
) -> Vec<CatalogChapter> {
    let Ok(catalog) = doc.catalog() else {
        return Vec::new();
    };
    let Ok(outlines_id) = catalog.get(b"Outlines").and_then(Object::as_reference) else {
        return Vec::new();
    };
    let Ok(outlines_dict) = doc.get_dictionary(outlines_id) else {
        return Vec::new();
    };
    let Ok(mut cur_id) = outlines_dict.get(b"First").and_then(Object::as_reference) else {
        return Vec::new();
    };

    let mut items: Vec<(String, u32)> = Vec::new();
    let mut guard = 0usize;
    while guard < 200 {
        guard += 1;
        let Ok(item_dict) = doc.get_dictionary(cur_id) else {
            break;
        };
        let title = item_dict
            .get(b"Title")
            .ok()
            .and_then(decode_pdf_text)
            .map(|s| sanitize_catalog_text(&s))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Section {}", items.len() + 1));
        if let Some(pnum) = resolve_outline_page(doc, item_dict, id_to_page) {
            items.push((title, pnum));
        }
        match item_dict.get(b"Next").and_then(Object::as_reference) {
            Ok(next_id) => cur_id = next_id,
            Err(_) => break,
        }
    }

    if items.is_empty() {
        return Vec::new();
    }

    items.sort_by_key(|(_, p)| *p);
    let mut chapters = Vec::new();
    for i in 0..items.len() {
        let (ref title, start_page) = items[i];
        let end_page = if i + 1 < items.len() {
            items[i + 1].1.saturating_sub(1).max(start_page)
        } else {
            page_count
        };
        chapters.push(CatalogChapter {
            num: (i + 1) as u32,
            title: title.trim().to_string(),
            start_page,
            end_page: end_page.min(page_count),
        });
    }
    chapters
}

fn resolve_outline_page(
    doc: &Document,
    item_dict: &lopdf::Dictionary,
    id_to_page: &HashMap<ObjectId, u32>,
) -> Option<u32> {
    if let Ok(dest) = item_dict.get(b"Dest") {
        if let Some(p) = page_from_dest(doc, dest, id_to_page) {
            return Some(p);
        }
    }
    if let Ok(action_obj) = item_dict.get(b"A") {
        let action_dict = match action_obj {
            Object::Reference(id) => doc.get_dictionary(*id).ok(),
            Object::Dictionary(d) => Some(d),
            _ => None,
        };
        if let Some(d) = action_dict {
            if let Ok(dest) = d.get(b"D") {
                return page_from_dest(doc, dest, id_to_page);
            }
        }
    }
    None
}

fn page_from_dest(
    doc: &Document,
    dest: &Object,
    id_to_page: &HashMap<ObjectId, u32>,
) -> Option<u32> {
    let arr = match dest {
        Object::Array(a) => a,
        Object::Reference(id) => doc.get_object(*id).ok()?.as_array().ok()?,
        _ => return None,
    };
    let page_ref = arr.first()?.as_reference().ok()?;
    id_to_page.get(&page_ref).copied()
}

fn decode_pdf_text(obj: &Object) -> Option<String> {
    match obj {
        Object::String(bytes, _) => {
            if let Some(payload) = bytes.strip_prefix(&[0xFE, 0xFF]) {
                let (pairs, _) = payload.as_chunks::<2>();
                let utf16: Vec<u16> = pairs.iter().copied().map(u16::from_be_bytes).collect();
                Some(String::from_utf16_lossy(&utf16).trim().to_string())
            } else {
                Some(String::from_utf8_lossy(bytes).trim().to_string())
            }
        }
        _ => None,
    }
}
