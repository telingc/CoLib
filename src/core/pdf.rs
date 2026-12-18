use crate::core::vault::CatalogChapter;
use anyhow::{bail, Context, Result};
use lopdf::{Document, Object, ObjectId};
use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::SystemTime;
use tokio::sync::{Mutex, OwnedMutexGuard};

/// Sequential page creation and replacement within a volume. Different books
/// are independent. Keep locks only while there are active readers or writers.
#[derive(Default)]
pub(super) struct BookJobs(Mutex<HashMap<String, Weak<Mutex<()>>>>);

// Bounding each book alone would allow an unbounded library. Keep a running
// estimate for this process, scanning the rest of the library only on the
// first write and when reaching the budget. Cache hits avoid this lock.
const PAGE_LIMIT: usize = 32;
const BYTE_LIMIT: u64 = 64 * 1024 * 1024;

pub(super) struct PageCache {
    root: PathBuf,
    limit: u64,
    used: std::sync::Mutex<Option<u64>>,
}

fn regular(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false; // junctions and other reparse points
        }
    }
    !meta.is_symlink()
}

fn folder(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| m.is_dir() && regular(&m))
}

#[derive(Eq, PartialEq, Ord, PartialOrd)]
struct Slice {
    modified: Option<SystemTime>,
    path: PathBuf,
    bytes: u64,
}

fn slices(dir: &Path) -> io::Result<Vec<Slice>> {
    let mut files = Vec::new();
    if !folder(dir) {
        return Ok(files);
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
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
        let meta = entry.metadata()?;
        if regular(&meta) && meta.is_file() {
            files.push(Slice {
                modified: meta.modified().ok(),
                path: entry.path(),
                bytes: meta.len(),
            });
        }
    }
    Ok(files)
}

fn trim(mut files: Vec<Slice>, current: &Path, max_pages: usize, max_bytes: u64) -> (u64, u64) {
    let mut count = files.len();
    let mut total = files.iter().map(|f| f.bytes).sum::<u64>();
    let original = total;
    if count > max_pages || total > max_bytes {
        files.sort_unstable();
        for file in files {
            if count <= max_pages && total <= max_bytes {
                break;
            }
            if file.path != current && fs::remove_file(file.path).is_ok() {
                count -= 1;
                total -= file.bytes;
            }
        }
    }
    (total, original - total)
}

impl PageCache {
    pub fn new(root: PathBuf, limit: u64) -> Self {
        Self {
            root,
            limit,
            used: std::sync::Mutex::new(None),
        }
    }

    fn safe_root(&self) -> bool {
        self.root.parent().is_some_and(folder) && folder(&self.root)
    }

    pub fn load(&self, slug: &str, page: u32, original: Option<SystemTime>) -> Option<Vec<u8>> {
        if self.limit == 0 || !self.safe_root() {
            return None;
        }
        let dir = self.root.join(slug);
        if !folder(&dir) {
            return None;
        }
        let path = dir.join(format!("p{page}.pdf"));
        let meta = path.symlink_metadata().ok()?;
        if !regular(&meta)
            || !meta.is_file()
            || meta.len() > self.limit.min(BYTE_LIMIT)
            || meta.modified().ok()? < original?
        {
            return None;
        }
        // Another volume may trim this page between metadata and read.
        fs::read(path)
            .ok()
            .filter(|data| data.starts_with(b"%PDF-"))
    }

    pub fn invalidate(&self, slug: &str) {
        if self.limit == 0 {
            return;
        }
        let Ok(mut used) = self.used.lock() else {
            return;
        };
        if !self.safe_root() {
            return;
        }
        let Ok(files) = slices(&self.root.join(slug)) else {
            *used = None;
            return;
        };
        for file in files {
            if fs::remove_file(file.path).is_ok() {
                *used = used.map(|n| n.saturating_sub(file.bytes));
            }
        }
    }

    pub fn store(&self, slug: &str, page: u32, bytes: &[u8]) -> io::Result<()> {
        let len = bytes.len() as u64;
        if len > self.limit.min(BYTE_LIMIT) || len == 0 || page == 0 {
            return Ok(());
        }
        let tmp_dir = self
            .root
            .parent()
            .ok_or_else(|| io::Error::other("invalid cache path"))?;
        fs::create_dir_all(tmp_dir)?;
        if !folder(tmp_dir) {
            return Ok(());
        }
        fs::create_dir_all(&self.root)?;
        if !self.safe_root() {
            return Ok(());
        }
        let dir = self.root.join(slug);
        fs::create_dir_all(&dir)?;
        if !folder(&dir) {
            return Ok(());
        }
        let dest = dir.join(format!("p{page}.pdf"));
        let tmp = dir.join(format!("p{page}-{:016x}.tmp", rand::random::<u64>()));
        // Rendering and writing a large page must not stall unrelated books.
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)?;
        let written = file.write_all(bytes);
        drop(file);
        let result = written.and_then(|_| {
            let mut used = self
                .used
                .lock()
                .map_err(|_| io::Error::other("cache unavailable"))?;
            let previous = match dest.symlink_metadata() {
                Ok(meta) if meta.is_file() && regular(&meta) => meta.len(),
                Ok(_) => return Err(io::Error::other("unexpected page type")),
                Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
                Err(e) => return Err(e),
            };
            fs::rename(&tmp, &dest)?;
            let estimate = used.take();
            let (_, removed) = trim(slices(&dir)?, &dest, PAGE_LIMIT, BYTE_LIMIT);
            let total = estimate.map(|n| {
                n.saturating_sub(previous)
                    .saturating_add(len)
                    .saturating_sub(removed)
            });
            if total.is_some_and(|n| n <= self.limit) {
                *used = total;
            } else {
                let mut all = Vec::new();
                for entry in fs::read_dir(&self.root)? {
                    let entry = entry?;
                    if entry.file_type()?.is_dir() {
                        all.extend(slices(&entry.path())?);
                    }
                }
                let size = all.iter().map(|f| f.bytes).sum::<u64>();
                // Reclaim some headroom to avoid scanning the entire library
                // repeatedly when reading several consecutive pages.
                *used = Some(if size > self.limit {
                    trim(
                        all,
                        &dest,
                        usize::MAX,
                        (self.limit - self.limit / 10).max(len),
                    )
                    .0
                } else {
                    size
                });
            }
            Ok(())
        });
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    #[test]
    fn shares_a_budget_across_books_and_recovers_existing_usage_on_restart() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("pdf-cache");
        let old = PageCache::new(root.clone(), 99);
        old.store("one", 1, b"%PDF-old")?;
        old.store("two", 2, b"%PDF-older")?;
        let keep = root.join("one/archive.pdf");
        fs::write(&keep, b"never delete")?;
        let next = PageCache::new(root.clone(), 20);
        next.store("three", 3, b"%PDF-fresh")?;
        let usage = || {
            ["one", "two", "three"]
                .iter()
                .flat_map(|s| slices(&root.join(s)).unwrap())
                .map(|f| f.bytes)
                .sum::<u64>()
        };
        assert!(usage() <= 20);
        assert_eq!(*next.used.lock().unwrap(), Some(usage()));
        assert_eq!(
            next.load("three", 3, Some(SystemTime::UNIX_EPOCH)).unwrap(),
            b"%PDF-fresh"
        );
        next.store("three", 3, b"%PDF-short")?;
        assert_eq!(*next.used.lock().unwrap(), Some(usage()));
        next.invalidate("one");
        next.invalidate("three");
        assert_eq!(*next.used.lock().unwrap(), Some(usage()));
        assert_eq!(fs::read(&keep)?, b"never delete");
        next.store("three", 4, &[0; 21])?;
        assert!(!root.join("three/p4.pdf").exists());
        let off = PageCache::new(root.clone(), 0);
        off.store("disabled", 1, b"%PDF-page")?;
        assert!(!root.join("disabled").exists());
        Ok(())
    }

    #[test]
    fn parallel_volumes_keep_exact_size_and_skip_an_unrelated_directory() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("pdf-cache");
        let cache = PageCache::new(root.clone(), 96);
        std::thread::scope(|tasks| {
            for book in ["a", "b", "c", "d"] {
                let cache = &cache;
                tasks.spawn(move || {
                    for p in 1..10 {
                        cache.store(book, p, b"%PDF-page").unwrap();
                    }
                });
            }
        });
        let bytes = ["a", "b", "c", "d"]
            .iter()
            .flat_map(|s| slices(&root.join(s)).unwrap())
            .map(|f| f.bytes)
            .sum::<u64>();
        assert!(bytes > 0 && bytes <= 96);
        assert_eq!(*cache.used.lock().unwrap(), Some(bytes));
        let external = temp.path().join("originals");
        fs::create_dir(&external)?;
        fs::write(external.join("p1.pdf"), b"%PDF-original")?;
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&external, root.join("linked"))?;
            assert!(cache
                .load("linked", 1, Some(SystemTime::UNIX_EPOCH))
                .is_none());
            cache.invalidate("linked");
            cache.store("linked", 1, b"%PDF-other")?;
        }
        cache.store("a", 18, &[0; 96])?;
        assert_eq!(fs::read(external.join("p1.pdf"))?, b"%PDF-original");
        Ok(())
    }

    #[test]
    fn evicts_only_page_slices_and_keeps_the_just_rendered_page() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("pdf-cache");
        let dir = &root.join("book");
        fs::create_dir_all(dir).unwrap();
        let cache = PageCache::new(root, BYTE_LIMIT * 2);
        for name in ["source.pdf", "p01.pdf", "p0.pdf", "p1.tmp", "preview.pdf"] {
            fs::write(dir.join(name), b"keep").unwrap();
        }
        for page in 1..=35 {
            cache.store("book", page, b"%PDF-page").unwrap();
        }
        assert_eq!(fs::read_dir(dir).unwrap().count(), PAGE_LIMIT + 5);
        let current = dir.join("p35.pdf");
        trim(slices(dir).unwrap(), &current, 10, 9);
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
