use crate::core::vault::CatalogChapter;
use anyhow::{bail, Context, Result};
use lopdf::{Document, Object, ObjectId};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct PdfInspection {
    pub title: String,
    pub page_count: u32,
    pub chapters: Vec<CatalogChapter>,
}

pub fn inspect_pdf(path: &Path, fallback_title: &str) -> Result<PdfInspection> {
    let doc = Document::load(path)
        .with_context(|| format!("failed to load PDF {}", path.display()))?;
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
    let mut raw_chapters = extract_outline_chapters(&doc, &id_to_page, page_count);
    if raw_chapters.is_empty() {
        raw_chapters = build_fallback_chapters(page_count);
    }

    Ok(PdfInspection {
        title,
        page_count,
        chapters: raw_chapters,
    })
}

fn sanitize_catalog_text(s: &str) -> String {
    s.replace('|', "/")
        .replace(['\r', '\n', '\t'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn slice_pdf_pages(path: &Path, start_page: u32, end_page: u32) -> Result<Vec<u8>> {
    let mut doc = Document::load(path)
        .with_context(|| format!("failed to load PDF {}", path.display()))?;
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
            status: "unparsed".to_string(),
            concepts_count: 0,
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
        Object::Array(a) => a.clone(),
        Object::Reference(id) => doc.get_object(*id).ok()?.as_array().ok()?.clone(),
        _ => return None,
    };
    let page_ref = arr.first()?.as_reference().ok()?;
    id_to_page.get(&page_ref).copied()
}

fn build_fallback_chapters(page_count: u32) -> Vec<CatalogChapter> {
    if page_count <= 30 {
        return vec![CatalogChapter {
            num: 1,
            title: "全本正文".to_string(),
            start_page: 1,
            end_page: page_count,
            status: "unparsed".to_string(),
            concepts_count: 0,
        }];
    }
    let chunk = 25u32;
    let mut chapters = Vec::new();
    let mut start = 1u32;
    let mut num = 1u32;
    while start <= page_count {
        let end = (start + chunk - 1).min(page_count);
        chapters.push(CatalogChapter {
            num,
            title: format!("Part {num} (pp. {start}-{end})"),
            start_page: start,
            end_page: end,
            status: "unparsed".to_string(),
            concepts_count: 0,
        });
        start = end + 1;
        num += 1;
    }
    chapters
}

fn decode_pdf_text(obj: &Object) -> Option<String> {
    match obj {
        Object::String(bytes, _) => {
            if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
                let utf16: Vec<u16> = bytes[2..]
                    .chunks_exact(2)
                    .map(|c| u16::from_be_bytes([c[0], c[1]]))
                    .collect();
                Some(String::from_utf16_lossy(&utf16).trim().to_string())
            } else {
                Some(String::from_utf8_lossy(bytes).trim().to_string())
            }
        }
        _ => None,
    }
}
