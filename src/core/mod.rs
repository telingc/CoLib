pub mod auth;
pub mod bounty;
pub mod config;
pub mod db;
mod devices;
pub mod git;
pub mod live;
pub mod lookup;
pub mod members;
mod online;
pub mod pdf;
mod receipts;
mod revisions;
pub mod search;
pub mod service;
mod snapshot;
pub mod vault;

/// A stable code for agents. Human explanations may change independently.
#[derive(Debug)]
pub(crate) struct Rejection {
    pub code: &'static str,
    message: String,
}

impl std::fmt::Display for Rejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Rejection {}

pub(crate) fn reject(code: &'static str, message: impl Into<String>) -> anyhow::Error {
    Rejection {
        code,
        message: message.into(),
    }
    .into()
}
