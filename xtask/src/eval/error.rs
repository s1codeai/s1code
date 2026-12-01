use std::io;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum EvalError {
    #[error("reading {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("writing {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("{path}:{line}: {source}")]
    Case {
        path: PathBuf,
        line: usize,
        source: serde_json::Error,
    },
    #[error("case {case}: {message}")]
    Invalid { case: String, message: String },
    #[error("template {path}: {message}")]
    Template { path: PathBuf, message: String },
    #[error("no case matches --case")]
    NoCase,
    #[error("Model API {status}: {body}")]
    Api { status: u16, body: String },
    #[error("model request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("s1code's {tool} handler: {message}")]
    Daemon { tool: &'static str, message: String },
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
}

impl EvalError {
    pub fn invalid(case: &str, message: impl Into<String>) -> Self {
        Self::Invalid {
            case: case.to_owned(),
            message: message.into(),
        }
    }
}
