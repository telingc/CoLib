use anyhow::Result;
use std::env;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub host: String,
    pub port: u16,
    pub public_url: String,
    pub data_dir: PathBuf,
    pub vault_dir: PathBuf,
    pub pdf_dir: PathBuf,
    pub db_path: PathBuf,
    pub prompts_dir: PathBuf,
    pub git_remote: Option<String>,
    pub git_branch: String,
    pub git_auto_push: bool,
    pub gemini_api_key: Option<String>,
    pub gemini_model: String,
    pub gemini_high_model: String,
    pub gemini_embed_model: String,
    pub embed_dim: usize,
    pub mock_ai: bool,
    pub max_md_bytes: usize,
    pub max_pdf_bytes: usize,
    pub short_pdf_max_pages: u32,
    pub member_hourly_limit: usize,
    pub daily_ai_call_limit: usize,
}

impl AppConfig {
    pub fn from_env() -> Result<Self> {
        let _ = dotenvy::dotenv();

        let host = env_or("COLIB_HOST", "127.0.0.1");
        let port: u16 = env_parse("COLIB_PORT", 3456);
        let public_url = env::var("COLIB_PUBLIC_URL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("http://{host}:{port}"));

        let data_dir = PathBuf::from(env_or("COLIB_DATA_DIR", "./data"));
        let vault_dir = env::var("COLIB_VAULT_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("vault"));
        let pdf_dir = env::var("COLIB_PDF_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("library").join("pdfs"));
        let db_path = env::var("COLIB_DB_PATH")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("state.db"));
        let prompts_dir = env::var("COLIB_PROMPTS_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("prompts"));

        let git_remote = env::var("COLIB_GIT_REMOTE")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let git_branch = env_or("COLIB_GIT_BRANCH", "main");
        let git_auto_push = env::var("COLIB_GIT_AUTO_PUSH")
            .ok()
            .map(|v| parse_bool(&v))
            .unwrap_or_else(|| git_remote.is_some());

        let gemini_api_key = env::var("GEMINI_API_KEY")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let gemini_model = env_or("COLIB_GEMINI_MODEL", "gemini-2.5-flash");
        let gemini_high_model = env_or("COLIB_GEMINI_HIGH_MODEL", "gemini-2.5-pro");
        let gemini_embed_model = env_or("COLIB_GEMINI_EMBED_MODEL", "gemini-embedding-001");
        let embed_dim: usize = env_parse("COLIB_EMBED_DIM", 768);

        let mock_ai = env::var("COLIB_MOCK_AI")
            .ok()
            .map(|v| parse_bool(&v))
            .unwrap_or(false);

        Ok(Self {
            host,
            port,
            public_url,
            data_dir,
            vault_dir,
            pdf_dir,
            db_path,
            prompts_dir,
            git_remote,
            git_branch,
            git_auto_push,
            gemini_api_key,
            gemini_model,
            gemini_high_model,
            gemini_embed_model,
            embed_dim,
            mock_ai,
            max_md_bytes: env_parse("COLIB_MAX_MD_BYTES", 2 * 1024 * 1024),
            max_pdf_bytes: env_parse("COLIB_MAX_PDF_BYTES", 150 * 1024 * 1024),
            short_pdf_max_pages: env_parse("COLIB_SHORT_PDF_MAX_PAGES", 30),
            member_hourly_limit: env_parse("COLIB_MEMBER_HOURLY_LIMIT", 30),
            daily_ai_call_limit: env_parse("COLIB_DAILY_AI_CALL_LIMIT", 300),
        })
    }

    pub fn with_data_dir(&mut self, data_dir: PathBuf) {
        self.vault_dir = data_dir.join("vault");
        self.pdf_dir = data_dir.join("library").join("pdfs");
        self.db_path = data_dir.join("state.db");
        self.prompts_dir = data_dir.join("prompts");
        self.data_dir = data_dir;
    }

    pub fn for_test(base_dir: PathBuf) -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 0,
            public_url: "http://127.0.0.1:0".to_string(),
            data_dir: base_dir.clone(),
            vault_dir: base_dir.join("vault"),
            pdf_dir: base_dir.join("library").join("pdfs"),
            db_path: base_dir.join("state.db"),
            prompts_dir: base_dir.join("prompts"),
            git_remote: None,
            git_branch: "main".to_string(),
            git_auto_push: false,
            gemini_api_key: None,
            gemini_model: "gemini-2.5-flash".to_string(),
            gemini_high_model: "gemini-2.5-pro".to_string(),
            gemini_embed_model: "gemini-embedding-001".to_string(),
            embed_dim: 768,
            mock_ai: true,
            max_md_bytes: 2 * 1024 * 1024,
            max_pdf_bytes: 150 * 1024 * 1024,
            short_pdf_max_pages: 30,
            member_hourly_limit: 100,
            daily_ai_call_limit: 500,
        }
    }
}

fn env_or(key: &str, default: &str) -> String {
    env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default.to_string())
}

fn env_parse<T: std::str::FromStr>(key: &str, default: T) -> T {
    env::var(key)
        .ok()
        .and_then(|s| s.trim().parse::<T>().ok())
        .unwrap_or(default)
}

fn parse_bool(val: &str) -> bool {
    matches!(
        val.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}
