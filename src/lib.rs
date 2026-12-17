pub mod adapters;
pub mod core;
/// Bump only when the local bootstrap, skills or transfer scripts need shipping.
pub const CLIENT_VERSION: &str = include_str!("client/VERSION").trim_ascii();
pub mod prompts;
