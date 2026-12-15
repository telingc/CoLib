use crate::core::config::AppConfig;
use crate::core::db::Db;
use crate::prompts::PromptStore;
use anyhow::{bail, Context, Result};
use base64::Engine;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompileInput {
    pub schema_md: String,
    pub index_md: String,
    pub open_questions_md: String,
    pub member_id: String,
    pub source_rel_path: String,
    pub source_title: String,
    pub source_kind: String, // "note" | "question" | "insight" | "chapter" | "handout"
    pub source_text: String,
    pub library_citation: Option<String>,
    pub related_pages: Vec<(String, String)>, // (path, content)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConceptUpdate {
    pub path: String, // must be under wiki/concepts/ or wiki/topics/
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub markdown_body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompilePlan {
    #[serde(default)]
    pub source_summary: String,
    #[serde(default)]
    pub source_tags: Vec<String>,
    #[serde(default)]
    pub concept_updates: Vec<ConceptUpdate>,
    #[serde(default)]
    pub new_bounty_title: Option<String>,
    #[serde(default)]
    pub new_bounty_citation: Option<String>,
    #[serde(default)]
    pub resolves_bounty_id: Option<String>,
    #[serde(default)]
    pub log_summary: String,
}

/// Gemini `generationConfig.responseSchema` enforcing `CompilePlan` field names and types.
pub fn compile_plan_response_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "OBJECT",
        "properties": {
            "source_summary": { "type": "STRING" },
            "source_tags": {
                "type": "ARRAY",
                "items": { "type": "STRING" }
            },
            "concept_updates": {
                "type": "ARRAY",
                "items": {
                    "type": "OBJECT",
                    "properties": {
                        "path": { "type": "STRING" },
                        "title": { "type": "STRING" },
                        "summary": { "type": "STRING" },
                        "tags": {
                            "type": "ARRAY",
                            "items": { "type": "STRING" }
                        },
                        "markdown_body": { "type": "STRING" }
                    },
                    "required": ["path", "title", "summary", "tags", "markdown_body"]
                }
            },
            "new_bounty_title": { "type": "STRING", "nullable": true },
            "new_bounty_citation": { "type": "STRING", "nullable": true },
            "resolves_bounty_id": { "type": "STRING", "nullable": true },
            "log_summary": { "type": "STRING" }
        },
        "required": ["source_summary", "source_tags", "concept_updates", "log_summary"]
    })
}

/// Parse `CompilePlan` from raw LLM text, stripping optional Markdown code fences.
pub fn parse_compile_plan_json(raw: &str) -> Result<CompilePlan> {
    let trimmed = raw.trim();
    let unwrapped = if trimmed.starts_with("```") {
        let mut lines = trimmed.lines();
        let _first = lines.next();
        let rest: Vec<&str> = lines.collect();
        if rest.last().is_some_and(|l| l.trim().starts_with("```")) {
            rest[..rest.len() - 1].join("\n")
        } else {
            rest.join("\n")
        }
    } else {
        trimmed.to_string()
    };
    serde_json::from_str(unwrapped.trim())
        .with_context(|| format!("failed to parse CompilePlan JSON: {raw}"))
}

#[derive(Debug, Clone)]
pub struct DuplicatePair {
    pub path_a: String,
    pub path_b: String,
    pub similarity: f64,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait AiBackend: Send + Sync {
    fn embed<'a>(&'a self, text: &'a str, task_type: &'a str) -> BoxFuture<'a, Result<Vec<f32>>>;
    fn transcribe_pdf_batch<'a>(
        &'a self,
        pdf_bytes: &'a [u8],
        book_title: &'a str,
        page_start: u32,
        page_end: u32,
        high_quality: bool,
    ) -> BoxFuture<'a, Result<String>>;
    fn compile_wiki<'a>(&'a self, input: &'a CompileInput) -> BoxFuture<'a, Result<CompilePlan>>;
    fn semantic_lint<'a>(&'a self, pairs: &'a [DuplicatePair]) -> BoxFuture<'a, Result<String>>;
}

pub struct GeminiClient {
    http: Client,
    api_key: String,
    model: String,
    high_model: String,
    embed_model: String,
    embed_dim: usize,
    daily_limit: usize,
    db: Db,
    prompts: Arc<PromptStore>,
}

impl GeminiClient {
    pub fn new(config: &AppConfig, db: Db, prompts: Arc<PromptStore>) -> Result<Self> {
        let api_key = config
            .gemini_api_key
            .clone()
            .context("GEMINI_API_KEY is required when mock_ai is disabled")?;
        let http = Client::builder()
            .timeout(Duration::from_secs(120))
            .build()?;
        Ok(Self {
            http,
            api_key,
            model: config.gemini_model.clone(),
            high_model: config.gemini_high_model.clone(),
            embed_model: config.gemini_embed_model.clone(),
            embed_dim: config.embed_dim,
            daily_limit: config.daily_ai_call_limit,
            db,
            prompts,
        })
    }

    async fn post_with_retry(&self, url: &str, body: &serde_json::Value) -> Result<serde_json::Value> {
        if !self.db.consume_ai_budget(self.daily_limit)? {
            bail!("daily Gemini API call limit ({}) reached", self.daily_limit);
        }
        let mut delay_ms = 800u64;
        for attempt in 0..3 {
            let resp = self
                .http
                .post(url)
                .header("x-goog-api-key", &self.api_key)
                .json(body)
                .send()
                .await?;
            let status = resp.status();
            if status.is_success() {
                return Ok(resp.json::<serde_json::Value>().await?);
            }
            if (status.as_u16() == 429 || status.is_server_error()) && attempt < 2 {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                delay_ms *= 2;
                continue;
            }
            let err_text = resp.text().await.unwrap_or_default();
            bail!("Gemini API HTTP {}: {}", status, err_text);
        }
        bail!("Gemini API retries exhausted")
    }
}

impl AiBackend for GeminiClient {
    fn embed<'a>(&'a self, text: &'a str, task_type: &'a str) -> BoxFuture<'a, Result<Vec<f32>>> {
        Box::pin(async move {
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:embedContent",
                self.embed_model
            );
            let clipped: String = text.chars().take(6000).collect();
            let body = serde_json::json!({
                "model": format!("models/{}", self.embed_model),
                "content": { "parts": [{ "text": clipped }] },
                "taskType": task_type,
                "outputDimensionality": self.embed_dim
            });
            let json = self.post_with_retry(&url, &body).await?;
            let vals = json["embedding"]["values"]
                .as_array()
                .context("missing embedding.values in Gemini response")?;
            let vec: Vec<f32> = vals
                .iter()
                .filter_map(|v| v.as_f64().map(|f| f as f32))
                .collect();
            Ok(vec)
        })
    }

    fn transcribe_pdf_batch<'a>(
        &'a self,
        pdf_bytes: &'a [u8],
        book_title: &'a str,
        page_start: u32,
        page_end: u32,
        high_quality: bool,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let model = if high_quality { &self.high_model } else { &self.model };
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
                model
            );
            let b64 = base64::engine::general_purpose::STANDARD.encode(pdf_bytes);
            let prompt = self.prompts.render_pdf_transcribe(book_title, page_start, page_end);
            let body = serde_json::json!({
                "contents": [{
                    "parts": [
                        { "text": prompt },
                        { "inlineData": { "mimeType": "application/pdf", "data": b64 } }
                    ]
                }],
                "generationConfig": { "temperature": 0.1 }
            });
            let json = self.post_with_retry(&url, &body).await?;
            let text = json["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .context("missing text in Gemini PDF transcription response")?;
            Ok(text.to_string())
        })
    }

    fn compile_wiki<'a>(&'a self, input: &'a CompileInput) -> BoxFuture<'a, Result<CompilePlan>> {
        Box::pin(async move {
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
                self.model
            );
            let related_ctx = input
                .related_pages
                .iter()
                .map(|(p, c)| format!("=== {p} ===\n{c}"))
                .collect::<Vec<_>>()
                .join("\n\n");

            let citation = input.library_citation.as_deref().unwrap_or("无");
            let prompt = self.prompts.render_compile(&[
                ("schema_md", &input.schema_md),
                ("index_md", &input.index_md),
                ("open_questions_md", &input.open_questions_md),
                ("related_ctx", &related_ctx),
                ("member_id", &input.member_id),
                ("source_kind", &input.source_kind),
                ("source_rel_path", &input.source_rel_path),
                ("source_title", &input.source_title),
                ("library_citation", citation),
                ("source_text", &input.source_text),
            ]);

            let body = serde_json::json!({
                "contents": [{ "parts": [{ "text": prompt }] }],
                "generationConfig": {
                    "temperature": 0.2,
                    "responseMimeType": "application/json",
                    "responseSchema": compile_plan_response_schema()
                }
            });
            let json = self.post_with_retry(&url, &body).await?;
            let raw_text = json["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .context("missing JSON text in Gemini compile_wiki response")?;
            parse_compile_plan_json(raw_text)
        })
    }

    fn semantic_lint<'a>(&'a self, pairs: &'a [DuplicatePair]) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            if pairs.is_empty() {
                return Ok("未发现高相似度疑似重复概念对。".to_string());
            }
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
                self.model
            );
            let lines = pairs
                .iter()
                .map(|p| format!("- `{}` <-> `{}` (cosine={:.3})", p.path_a, p.path_b, p.similarity))
                .collect::<Vec<_>>()
                .join("\n");
            let prompt = self.prompts.render_semantic_lint(&lines);
            let body = serde_json::json!({
                "contents": [{ "parts": [{ "text": prompt }] }],
                "generationConfig": { "temperature": 0.2 }
            });
            let json = self.post_with_retry(&url, &body).await?;
            let txt = json["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .unwrap_or("语义巡检完成。")
                .to_string();
            Ok(txt)
        })
    }
}

/// Deterministic offline AI backend for local testing (`--mock-ai`) and tests.
pub struct MockAiClient {
    pub embed_dim: usize,
}

impl MockAiClient {
    pub fn new(embed_dim: usize) -> Self {
        Self { embed_dim }
    }
}

impl AiBackend for MockAiClient {
    fn embed<'a>(&'a self, text: &'a str, _task_type: &'a str) -> BoxFuture<'a, Result<Vec<f32>>> {
        Box::pin(async move { Ok(deterministic_hash_embedding(text, self.embed_dim)) })
    }

    fn transcribe_pdf_batch<'a>(
        &'a self,
        _pdf_bytes: &'a [u8],
        book_title: &'a str,
        page_start: u32,
        page_end: u32,
        _high_quality: bool,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let mut out = format!("## {book_title} (pp. {page_start}-{page_end})\n\n");
            for p in page_start..=page_end {
                out.push_str(&format!(
                    "<!-- p.{p} -->\n\n### Page {p}\n\n本页包含来自《{book_title}》第 {p} 页的核心公式与推导：$$\\nabla \\cdot \\mathbf{{E}} = \\frac{{\\rho}}{{\\varepsilon_0}}$$\n\n"
                ));
            }
            Ok(out)
        })
    }

    fn compile_wiki<'a>(&'a self, input: &'a CompileInput) -> BoxFuture<'a, Result<CompilePlan>> {
        Box::pin(async move {
            let slug = crate::core::vault::slugify(&input.source_title);
            let concept_path = format!("wiki/concepts/{slug}.md");
            let cite_line = input
                .library_citation
                .as_deref()
                .map(|c| format!("- [{c}]：原文与边界条件摘录。"))
                .unwrap_or_else(|| "- _暂无直接馆藏教材页码引用，待后续关联。_".to_string());

            let source_slug = std::path::Path::new(&input.source_rel_path)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| slug.clone());

            let preview: String = input
                .source_text
                .lines()
                .filter(|l| !l.trim().is_empty() && !l.trim().starts_with("---"))
                .take(4)
                .collect::<Vec<_>>()
                .join(" ");
            let summary = if preview.is_empty() {
                input.source_title.clone()
            } else {
                crate::core::search::truncate_chars(&preview, 80)
            };

            let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
            let body = format!(
                "# {}\n\n{}\n\n## 馆藏权威出处\n{}\n\n## 小组共学理解\n- [@{}, {} · [[wiki/sources/{}.md]]]: {}\n\n## 关联概念\n- [[INDEX.md]]\n",
                input.source_title,
                summary,
                cite_line,
                input.member_id,
                today,
                source_slug,
                crate::core::search::truncate_chars(input.source_text.trim(), 220)
            );

            let (new_bounty_title, new_bounty_citation) = if input.source_kind == "question" {
                (
                    Some(input.source_title.clone()),
                    Some(
                        input
                            .library_citation
                            .clone()
                            .unwrap_or_else(|| format!("@{} 提问", input.member_id)),
                    ),
                )
            } else {
                (None, None)
            };

            // Detect explicit bounty resolution marker like "resolves Q-001" or "解答 Q-001"
            let bounty_re = regex::Regex::new(r"(?i)(?:resolves|solve|解答|揭榜)\s+(Q-\d+)").unwrap();
            let resolves_bounty_id = bounty_re
                .captures(&input.source_text)
                .map(|c| c[1].to_uppercase());

            Ok(CompilePlan {
                source_summary: summary.clone(),
                source_tags: vec![input.source_kind.clone()],
                concept_updates: vec![ConceptUpdate {
                    path: concept_path,
                    title: input.source_title.clone(),
                    summary,
                    tags: vec![input.source_kind.clone()],
                    markdown_body: body,
                }],
                new_bounty_title,
                new_bounty_citation,
                resolves_bounty_id,
                log_summary: format!("整合《{}》", input.source_title),
            })
        })
    }

    fn semantic_lint<'a>(&'a self, pairs: &'a [DuplicatePair]) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            if pairs.is_empty() {
                Ok("Mock semantic lint: 概念页区分清晰，无重复冲突。".to_string())
            } else {
                let items = pairs
                    .iter()
                    .map(|p| format!("- `{}` 与 `{}` 相似度 {:.2}", p.path_a, p.path_b, p.similarity))
                    .collect::<Vec<_>>()
                    .join("\n");
                Ok(format!("Mock semantic lint 建议复核：\n{items}"))
            }
        })
    }
}

/// Deterministic feature-hashed + char-trigram 768d normalized vector for offline tests.
pub fn deterministic_hash_embedding(text: &str, dim: usize) -> Vec<f32> {
    let mut vec = vec![0.0f32; dim.max(1)];
    let lower = text.to_lowercase();

    // Word tokens
    for tok in lower
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
    {
        add_hashed_feature(&mut vec, tok.as_bytes(), 2.0);
    }

    // Character bigrams/trigrams for CJK & morphological overlap
    let chars: Vec<char> = lower.chars().filter(|c| !c.is_whitespace()).collect();
    for w in chars.windows(2) {
        let s: String = w.iter().collect();
        add_hashed_feature(&mut vec, s.as_bytes(), 1.0);
    }
    for w in chars.windows(3) {
        let s: String = w.iter().collect();
        add_hashed_feature(&mut vec, s.as_bytes(), 1.4);
    }

    let norm: f32 = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 0.0 {
        for v in &mut vec {
            *v /= norm;
        }
    } else if !vec.is_empty() {
        vec[0] = 1.0;
    }
    vec
}

fn add_hashed_feature(vec: &mut [f32], bytes: &[u8], weight: f32) {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let idx = u32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]]) as usize % vec.len();
    let sign = if digest[4] % 2 == 0 { 1.0 } else { -1.0 };
    vec[idx] += sign * weight;
}
