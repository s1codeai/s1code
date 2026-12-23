use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use s1_protocol::model::AgentKind;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSpec {
    pub id: String,
    pub name: String,
    pub kind: AgentKind,
    pub command: String,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

impl AgentSpec {
    pub fn new(id: &str, name: &str, kind: AgentKind, command: &str) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            kind,
            command: command.to_owned(),
            env: BTreeMap::new(),
        }
    }

    pub fn builtin(kind: AgentKind) -> Self {
        Self::new(kind.as_str(), kind.display_name(), kind, kind.as_str())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid agents file {path}: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
}

#[derive(Deserialize)]
struct AgentsFile {
    #[serde(default)]
    agents: Vec<AgentSpec>,
}

#[derive(Clone, Debug, Default)]
pub struct AgentRegistry {
    specs: Vec<AgentSpec>,
}

impl AgentRegistry {
    pub fn builtin() -> Self {
        Self {
            specs: [
                AgentKind::Claude,
                AgentKind::Codex,
                AgentKind::Agy,
                AgentKind::Grok,
                AgentKind::Dsh,
                AgentKind::Pi,
                AgentKind::Opencode,
            ]
            .map(AgentSpec::builtin)
            .to_vec(),
        }
    }

    pub fn empty() -> Self {
        Self::default()
    }

    pub fn load(config: &Path) -> Result<Self, RegistryError> {
        let specs = Self::file_specs(config)?
            .into_iter()
            .filter(|spec| spec.kind != AgentKind::Fake);
        Ok(specs.fold(Self::builtin(), Self::with))
    }

    pub fn load_with_fake(config: &Path) -> Result<Self, RegistryError> {
        let specs = Self::file_specs(config)?;
        Ok(specs.into_iter().fold(Self::builtin(), Self::with))
    }

    fn file_specs(config: &Path) -> Result<Vec<AgentSpec>, RegistryError> {
        if !config.exists() {
            return Ok(Vec::new());
        }
        let text = std::fs::read_to_string(config).map_err(|source| RegistryError::Read {
            path: config.to_owned(),
            source,
        })?;
        let file: AgentsFile = toml::from_str(&text).map_err(|source| RegistryError::Parse {
            path: config.to_owned(),
            source,
        })?;
        Ok(file.agents)
    }

    pub fn upsert(&mut self, spec: AgentSpec) {
        match self.specs.iter_mut().find(|s| s.id == spec.id) {
            Some(existing) => *existing = spec,
            None => self.specs.push(spec),
        }
    }

    pub fn with(mut self, spec: AgentSpec) -> Self {
        self.upsert(spec);
        self
    }

    pub fn get(&self, id: &str) -> Option<&AgentSpec> {
        self.specs.iter().find(|s| s.id == id)
    }

    pub fn specs(&self) -> &[AgentSpec] {
        &self.specs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_entries_override_and_extend_builtins() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("agents.toml");
        std::fs::write(
            &config,
            "[[agents]]\nid = \"claude\"\nname = \"Claude Code\"\nkind = \"claude\"\ncommand = \"/opt/bin/claude\"\n[agents.env]\nCLAUDE_CONFIG_DIR = \"/tmp/c\"\n",
        )
        .unwrap();
        let registry = AgentRegistry::load(&config).unwrap();
        let claude = registry.get("claude").unwrap();
        assert_eq!(claude.command, "/opt/bin/claude");
        assert_eq!(claude.env["CLAUDE_CONFIG_DIR"], "/tmp/c");
        assert_eq!(registry.get("codex").unwrap().kind, AgentKind::Codex);
    }

    #[test]
    fn missing_file_yields_builtins_and_bad_file_errors() {
        let dir = tempfile::tempdir().unwrap();
        let registry = AgentRegistry::load(&dir.path().join("none.toml")).unwrap();
        assert_eq!(registry.get("agy").unwrap().kind, AgentKind::Agy);
        let bad = dir.path().join("bad.toml");
        std::fs::write(&bad, "agents = 3").unwrap();
        assert!(matches!(
            AgentRegistry::load(&bad),
            Err(RegistryError::Parse { .. })
        ));
    }
}
