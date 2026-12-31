use clap::ValueEnum;
use serde::Serialize;

use super::case::Harness;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Model {
    #[value(name = "claude-sonnet-5-5")]
    ClaudeSonnet55,
    #[value(name = "claude-opus-5-5")]
    ClaudeOpus55,
    #[value(name = "gpt-6.1-sol")]
    Gpt61Sol,
    #[value(name = "gpt-6-astra")]
    Gpt6Astra,
    #[value(name = "gpt-6-luna")]
    Gpt6Luna,
}

impl Model {
    pub fn id(self) -> &'static str {
        match self {
            Self::ClaudeSonnet55 => "claude-sonnet-5-5",
            Self::ClaudeOpus55 => "claude-opus-5-5",
            Self::Gpt61Sol => "gpt-6.1-sol",
            Self::Gpt6Astra => "gpt-6-astra",
            Self::Gpt6Luna => "gpt-6-luna",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::ClaudeSonnet55 => "Sonnet 5.5",
            Self::ClaudeOpus55 => "Opus 5.5",
            Self::Gpt61Sol => "GPT-6.1 Sol",
            Self::Gpt6Astra => "GPT-6 Astra",
            Self::Gpt6Luna => "GPT-6 Luna",
        }
    }

    pub fn harness(self) -> Harness {
        match self {
            Self::ClaudeSonnet55 | Self::ClaudeOpus55 => Harness::Claude,
            Self::Gpt61Sol | Self::Gpt6Astra | Self::Gpt6Luna => Harness::Codex,
        }
    }

    pub fn price(self) -> Option<Price> {
        match self {
            Self::ClaudeSonnet55 => Some(Price::SONNET),
            Self::ClaudeOpus55 => Some(Price::OPUS),
            Self::Gpt61Sol | Self::Gpt6Astra | Self::Gpt6Luna => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ShellModel {
    #[value(name = "claude-haiku-5-5")]
    ClaudeHaiku55,
    #[value(name = "claude-sonnet-5-5")]
    ClaudeSonnet55,
    #[value(name = "claude-opus-5-5")]
    ClaudeOpus55,
    #[value(name = "gpt-6-luna")]
    Gpt6Luna,
    #[value(name = "gpt-6.1-terra")]
    Gpt61Terra,
}

impl ShellModel {
    pub fn id(self) -> &'static str {
        match self {
            Self::ClaudeHaiku55 => "claude-haiku-5-5",
            Self::ClaudeSonnet55 => "claude-sonnet-5-5",
            Self::ClaudeOpus55 => "claude-opus-5-5",
            Self::Gpt6Luna => "gpt-6-luna",
            Self::Gpt61Terra => "gpt-6.1-terra",
        }
    }

    pub fn price(self) -> Option<Price> {
        match self {
            Self::ClaudeHaiku55 => Some(Price::HAIKU),
            Self::ClaudeSonnet55 => Some(Price::SONNET),
            Self::ClaudeOpus55 => Some(Price::OPUS),
            Self::Gpt6Luna | Self::Gpt61Terra => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub cache_write: f64,
    pub cache_read: f64,
}

impl Price {
    const SONNET: Self = Self {
        input: 2.0,
        output: 10.0,
        cache_write: 2.5,
        cache_read: 0.2,
    };
    const HAIKU: Self = Self {
        input: 0.1,
        output: 0.5,
        cache_write: 0.125,
        cache_read: 0.01,
    };
    const OPUS: Self = Self {
        input: 4.0,
        output: 20.0,
        cache_write: 5.0,
        cache_read: 0.2,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl Effort {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }
}
