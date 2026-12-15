use std::fs;
use std::path::PathBuf;

const DEFAULT_COMPILE_PROMPT: &str = include_str!("compile.md");
const DEFAULT_PDF_TRANSCRIBE_PROMPT: &str = include_str!("pdf_transcribe.md");
const DEFAULT_SEMANTIC_LINT_PROMPT: &str = include_str!("semantic_lint.md");
const DEFAULT_MCP_INSTRUCTIONS: &str = include_str!("mcp_instructions.md");

const DEFAULT_SKILL_MD: &str = include_str!("skill/SKILL.md");
const DEFAULT_SKILL_INIT_WORKFLOW: &str = include_str!("skill/init-workflow.md");
const DEFAULT_SKILL_UPLOAD_TRANSFORM: &str = include_str!("skill/upload-transform.md");
const DEFAULT_SKILL_QUERY_AND_CITE: &str = include_str!("skill/query-and-cite.md");

/// Three-layer externalized prompt store with embedded defaults and optional runtime disk override.
#[derive(Debug, Clone, Default)]
pub struct PromptStore {
    override_dir: Option<PathBuf>,
}

impl PromptStore {
    pub fn new(override_dir: Option<PathBuf>) -> Self {
        Self { override_dir }
    }

    pub fn embedded() -> Self {
        Self { override_dir: None }
    }

    pub fn override_dir(&self) -> Option<&PathBuf> {
        self.override_dir.as_ref()
    }

    pub fn load_raw(&self, rel_name: &str, default_text: &'static str) -> String {
        if let Some(dir) = &self.override_dir {
            let candidate = dir.join(rel_name);
            if candidate.is_file() {
                if let Ok(content) = fs::read_to_string(&candidate) {
                    if !content.trim().is_empty() {
                        return content;
                    }
                }
            }
        }
        default_text.to_string()
    }

    pub fn render(&self, rel_name: &str, default_text: &'static str, vars: &[(&str, &str)]) -> String {
        let mut text = self.load_raw(rel_name, default_text);
        for (key, val) in vars {
            let placeholder = format!("{{{{{key}}}}}");
            text = text.replace(&placeholder, val);
        }
        text
    }

    pub fn render_compile(&self, vars: &[(&str, &str)]) -> String {
        self.render("compile.md", DEFAULT_COMPILE_PROMPT, vars)
    }

    pub fn render_pdf_transcribe(&self, book_title: &str, page_start: u32, page_end: u32) -> String {
        let p_start = page_start.to_string();
        let p_end = page_end.to_string();
        self.render(
            "pdf_transcribe.md",
            DEFAULT_PDF_TRANSCRIBE_PROMPT,
            &[
                ("book_title", book_title),
                ("page_start", &p_start),
                ("page_end", &p_end),
            ],
        )
    }

    pub fn render_semantic_lint(&self, pairs_list: &str) -> String {
        self.render(
            "semantic_lint.md",
            DEFAULT_SEMANTIC_LINT_PROMPT,
            &[("pairs_list", pairs_list)],
        )
    }

    pub fn mcp_instructions(&self) -> String {
        self.load_raw("mcp_instructions.md", DEFAULT_MCP_INSTRUCTIONS)
            .trim()
            .to_string()
    }

    pub fn render_skill_md(&self, member_id: &str) -> String {
        self.render("skill/SKILL.md", DEFAULT_SKILL_MD, &[("member_id", member_id)])
    }

    pub fn skill_init_workflow(&self) -> String {
        self.load_raw("skill/init-workflow.md", DEFAULT_SKILL_INIT_WORKFLOW)
    }

    pub fn skill_upload_transform(&self) -> String {
        self.load_raw("skill/upload-transform.md", DEFAULT_SKILL_UPLOAD_TRANSFORM)
    }

    pub fn skill_query_and_cite(&self) -> String {
        self.load_raw("skill/query-and-cite.md", DEFAULT_SKILL_QUERY_AND_CITE)
    }
}
