use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use s1_protocol::model::AgentInfo;
use serde::{Deserialize, Serialize};

use crate::client::AgentCommand;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    #[default]
    Acp,
    Claude,
    Codex,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSpec {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: AgentKind,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

impl AgentSpec {
    pub fn new(id: &str, name: &str, command: &str, args: &[&str]) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: AgentKind::Acp,
            command: command.to_owned(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            env: BTreeMap::new(),
        }
    }

    pub fn native(mut self, kind: AgentKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn is_native(&self) -> bool {
        self.kind != AgentKind::Acp
    }

    pub fn env(mut self, key: &str, value: &str) -> Self {
        self.env.insert(key.to_owned(), value.to_owned());
        self
    }

    pub fn command(&self, resolved: Option<&Path>) -> AgentCommand {
        AgentCommand {
            program: resolved
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| self.command.clone()),
            args: self.args.clone(),
            env: self
                .env
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        }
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
            specs: vec![
                AgentSpec::new("claude", "Claude Code", "claude", &[]).native(AgentKind::Claude),
                AgentSpec::new("codex", "Codex", "codex", &[]).native(AgentKind::Codex),
                AgentSpec::new("gemini", "Gemini CLI", "gemini", &["--experimental-acp"]),
                AgentSpec::new("opencode", "OpenCode", "opencode", &["acp"]),
            ],
        }
    }

    pub fn empty() -> Self {
        Self::default()
    }

    pub fn load(config: &Path) -> Result<Self, RegistryError> {
        let mut registry = Self::builtin();
        if !config.exists() {
            return Ok(registry);
        }
        let text = std::fs::read_to_string(config).map_err(|source| RegistryError::Read {
            path: config.to_owned(),
            source,
        })?;
        let file: AgentsFile = toml::from_str(&text).map_err(|source| RegistryError::Parse {
            path: config.to_owned(),
            source,
        })?;
        for spec in file.agents {
            registry.upsert(spec);
        }
        Ok(registry)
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

    pub fn resolve(&self, spec: &AgentSpec, path_env: Option<&OsStr>) -> Option<PathBuf> {
        which(&spec.command, path_env)
    }

    pub fn infos(&self, path_env: Option<&OsStr>) -> Vec<AgentInfo> {
        self.specs
            .iter()
            .map(|spec| AgentInfo {
                agent_id: spec.id.clone(),
                name: spec.name.clone(),
                available: self.resolve(spec, path_env).is_some(),
                version: None,
                models: Vec::new(),
                status: None,
            })
            .collect()
    }
}

pub fn which(program: &str, path_env: Option<&OsStr>) -> Option<PathBuf> {
    let candidate = Path::new(program);
    if candidate.components().count() > 1 {
        return is_executable(candidate).then(|| candidate.to_owned());
    }
    let path = path_env?;
    std::env::split_paths(path)
        .map(|dir| dir.join(program))
        .find(|p| is_executable(p))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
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
            "[[agents]]\nid = \"claude\"\nname = \"Claude Code\"\ncommand = \"/opt/acp/claude\"\n\n[[agents]]\nid = \"local\"\nname = \"Local\"\ncommand = \"local-acp\"\nargs = [\"--stdio\"]\n[agents.env]\nLOCAL_TOKEN = \"x\"\n",
        )
        .unwrap();
        let registry = AgentRegistry::load(&config).unwrap();
        assert_eq!(registry.get("claude").unwrap().command, "/opt/acp/claude");
        let local = registry.get("local").unwrap();
        assert_eq!(local.args, vec!["--stdio"]);
        assert_eq!(local.env["LOCAL_TOKEN"], "x");
        assert!(registry.get("codex").is_some());
    }

    #[test]
    fn missing_file_yields_builtins_and_bad_file_errors() {
        let dir = tempfile::tempdir().unwrap();
        let registry = AgentRegistry::load(&dir.path().join("none.toml")).unwrap();
        assert_eq!(registry.specs().len(), 4);
        let bad = dir.path().join("bad.toml");
        std::fs::write(&bad, "agents = 3").unwrap();
        assert!(matches!(
            AgentRegistry::load(&bad),
            Err(RegistryError::Parse { .. })
        ));
    }

    #[test]
    fn availability_follows_path() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("gemini");
        std::fs::write(&bin, "#!/bin/sh\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let registry = AgentRegistry::builtin();
        let infos = registry.infos(Some(dir.path().as_os_str()));
        let gemini = infos.iter().find(|i| i.agent_id == "gemini").unwrap();
        let opencode = infos.iter().find(|i| i.agent_id == "opencode").unwrap();
        assert!(gemini.available);
        assert!(!opencode.available);
        assert_eq!(registry.get("claude").unwrap().kind, AgentKind::Claude);
        assert_eq!(registry.get("codex").unwrap().command, "codex");
        assert_eq!(which(bin.to_str().unwrap(), None), Some(bin.clone()));
    }
}
