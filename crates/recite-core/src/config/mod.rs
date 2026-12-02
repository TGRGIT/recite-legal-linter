//! Configuration.
//!
//! Everything is TOML. A run resolves configuration in this order, later winning:
//!
//! 1. catalog defaults (per rule, per schema);
//! 2. the config file — `--config`, else the nearest `recite.toml` or
//!    `.recite.toml` walking up from the input file;
//! 3. command-line flags.
#[expect(
    clippy::module_inception,
    reason = "a leaf module is named after its primary item, `Config` (Google Rust style guide)"
)]
mod config;
mod file;
mod validate;

pub use config::{Config, CONFIG_NAMES};
pub use file::{
    AuthoritySection, ConfigFile, ConnectSection, DocumentType, DocxSection, GeneralSection,
    LookupSection, OptionsSection,
};
