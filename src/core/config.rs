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
    pub max_md_bytes: usize,
    pub max_pdf_bytes: usize,
    pub member_hourly_limit: usize,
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
            max_md_bytes: env_parse("COLIB_MAX_MD_BYTES", 2 * 1024 * 1024),
            max_pdf_bytes: env_parse("COLIB_MAX_PDF_BYTES", 150 * 1024 * 1024),
            member_hourly_limit: env_parse("COLIB_MEMBER_HOURLY_LIMIT", 30),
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
            max_md_bytes: 2 * 1024 * 1024,
            max_pdf_bytes: 150 * 1024 * 1024,
            member_hourly_limit: 100,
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
