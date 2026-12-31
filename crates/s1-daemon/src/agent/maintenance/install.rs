use std::io::Read;
use std::path::{Path, PathBuf};

use s1_protocol::model::AgentKind;
use s1_protocol::platform::canonicalize;
use s1_protocol::update::InstallMethod;
use s1_provider::{Env, LaunchCommand, StartError};
use serde::Deserialize;

use super::process::{probe, probe_output};
use crate::agent::path::{find_executable_in_env, is_executable_file};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Binary {
    pub resolved: PathBuf,
    pub real: PathBuf,
}

impl Binary {
    pub fn find(command: &LaunchCommand) -> Option<Self> {
        let resolved = tool(&command.program, &command.env)?;
        let real = canonicalize(&resolved).ok()?;
        Some(Self { resolved, real })
    }

    pub fn shares_installation(&self, other: &Self) -> bool {
        self.real == other.real || self.resolved == other.resolved
    }

    fn paths(&self) -> [&Path; 2] {
        [&self.resolved, &self.real]
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Action {
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub lock: String,
    pub env: Env,
}

impl Action {
    pub fn launch(&self) -> LaunchCommand {
        LaunchCommand {
            program: self.executable.to_string_lossy().into_owned(),
            args: self.args.clone(),
            env: self.env.clone(),
        }
    }

    pub fn display(&self) -> String {
        std::iter::once(self.executable.to_string_lossy())
            .chain(self.args.iter().map(|arg| arg.as_str().into()))
            .map(|word| {
                if word
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "/._:@=+-".contains(c))
                {
                    word.into_owned()
                } else {
                    format!("'{}'", word.replace('\'', "'\\''"))
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn new(
        executable: PathBuf,
        args: impl IntoIterator<Item = impl Into<String>>,
        lock: String,
        env: &Env,
    ) -> Self {
        Self {
            executable,
            args: args.into_iter().map(Into::into).collect(),
            lock,
            env: env.clone(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Source {
    Registry,
    Npm(PathBuf),
    Brew { name: String, cask: bool },
    Packager(Packager),
    Mise(String),
    Claude(&'static str),
    Codex,
    Agy,
    Grok,
    None,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Packager {
    Bun,
    Pnpm,
    VitePlus,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Installation {
    pub binary: Option<Binary>,
    pub method: InstallMethod,
    pub package: Option<&'static str>,
    pub action: Option<Action>,
    pub source: Source,
    pub manual_command: Option<String>,
    pub env: Env,
}

fn tool(program: &str, env: &Env) -> Option<PathBuf> {
    find_executable_in_env(program, env)
}

fn package(kind: AgentKind, version: Option<&semver::Version>) -> Option<&'static str> {
    match kind {
        AgentKind::Claude => Some("@anthropic-ai/claude-code"),
        AgentKind::Codex => Some("@openai/codex"),
        AgentKind::Opencode if version.is_some_and(|version| version.major >= 2) => {
            Some("@opencode/cli")
        }
        AgentKind::Opencode => Some("opencode-ai"),
        AgentKind::Pi => Some("@earendil-works/pi-coding-agent"),
        AgentKind::Dsh => Some("@deepseek-ai/dsh"),
        AgentKind::Grok => Some("@xai-official/grok"),
        AgentKind::Acp | AgentKind::Agy | AgentKind::Fake => None,
    }
}

fn has_segment(path: &Path, segment: &str) -> bool {
    path.to_string_lossy().contains(segment)
}

fn prefix_before(path: &Path, segment: &str) -> Option<PathBuf> {
    let path = path.to_str()?;
    let (prefix, suffix) = path.rsplit_once(segment)?;
    (!suffix.is_empty()).then(|| PathBuf::from(if prefix.is_empty() { "/" } else { prefix }))
}

fn wrapper(path: &Path) -> String {
    if path.metadata().is_ok_and(|meta| meta.len() <= 16_384) {
        let mut text = String::new();
        if std::fs::File::open(path)
            .and_then(|file| file.take(16_385).read_to_string(&mut text))
            .is_ok()
            && text.starts_with("#!")
        {
            return text;
        }
    }
    String::new()
}

fn is_wrapper(path: &Path) -> bool {
    let mut header = [0; 2];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut header))
        .map_or(true, |()| &header == b"#!")
}

fn inside(path: &Path, root: &Path) -> bool {
    path.strip_prefix(root)
        .is_ok_and(|rest| !rest.as_os_str().is_empty())
}

#[derive(Clone, Copy)]
enum GlobalManager {
    Bun,
    Pnpm,
    Volta,
    Yarn,
    VitePlus,
}

impl GlobalManager {
    fn command(self, package: &str) -> (&'static str, Vec<String>, InstallMethod, Source) {
        use InstallMethod as Method;
        let target = format!("{package}@latest");
        let (program, args, method, source): (_, &[_], _, _) = match self {
            Self::Bun => (
                "bun",
                &["i", "-g", &target],
                Method::Bun,
                Source::Packager(Packager::Bun),
            ),
            Self::Pnpm => (
                "pnpm",
                &["add", "-g", &target],
                Method::Pnpm,
                Source::Packager(Packager::Pnpm),
            ),
            Self::Yarn => (
                "yarn",
                &["global", "add", &target],
                Method::Yarn,
                Source::Registry,
            ),
            Self::Volta => (
                "volta",
                &["install", &target],
                Method::Volta,
                Source::Registry,
            ),
            Self::VitePlus => (
                "vp",
                &["i", "-g", package],
                Method::Npm,
                Source::Packager(Packager::VitePlus),
            ),
        };
        (
            program,
            args.iter().map(|arg| (*arg).to_owned()).collect(),
            method,
            source,
        )
    }
}

fn global_layout(binary: &Binary, package: &str, env: &Env) -> Option<GlobalManager> {
    use GlobalManager::{Bun, Pnpm, VitePlus, Volta, Yarn};
    let paths = binary.paths();
    if paths.iter().any(|path| {
        ["/.vite-plus/bin/", "/.local/share/vite-plus/bin/"]
            .iter()
            .any(|segment| has_segment(path, segment))
            || env
                .get("VP_HOME")
                .is_some_and(|root| inside(path, &Path::new(root).join("bin")))
    }) {
        return Some(VitePlus);
    }
    if paths.iter().any(|path| {
        has_segment(path, "/.bun/bin/")
            || env
                .get("BUN_INSTALL")
                .is_some_and(|root| inside(path, &Path::new(root).join("bin")))
    }) {
        return Some(Bun);
    }
    if paths.iter().any(|path| {
        ["/.local/share/pnpm/", "/Library/pnpm/", "/pnpm/global/"]
            .iter()
            .any(|segment| has_segment(path, segment))
            || env
                .get("PNPM_HOME")
                .is_some_and(|root| inside(path, Path::new(root)))
    }) {
        return Some(Pnpm);
    }
    if [
        "/yarn/global/node_modules/",
        "/yarn/data/global/node_modules/",
    ]
    .iter()
    .any(|segment| has_segment(&binary.real, segment))
    {
        return Some(Yarn);
    }
    let volta = binary.resolved.parent()?.parent()?;
    (volta.join("tools/image/packages").join(package).is_dir()
        && (binary.real.ends_with("volta-shim")
            || wrapper(&binary.real).trim_end()
                == "#!/bin/bash\nvolta run \"$(basename $0)\" \"$@\""))
        .then_some(Volta)
}

#[derive(Deserialize)]
struct MiseInstall {
    install_path: PathBuf,
    requested_version: Option<String>,
    active: Option<bool>,
}

async fn mise_which(mise: &Path, name: &str, env: &Env) -> Result<Option<PathBuf>, StartError> {
    let mut offline = env.clone();
    offline.insert("MISE_OFFLINE".into(), "1".into());
    let failed = || StartError::Failed(format!("mise which {name}"));
    let (code, output) = probe_output(mise, &["which", name], &offline)
        .await
        .ok_or_else(failed)?;
    if code == 1 {
        return Ok(None);
    }
    let path = Path::new(output.trim());
    if code != 0 || !path.is_absolute() {
        return Err(failed());
    }
    Ok(canonicalize(path)
        .ok()
        .filter(|target| !target.ends_with("mise") && is_executable_file(target)))
}

#[cfg(unix)]
async fn next_executable(name: &str, env: &Env, inactive: &Path) -> Result<PathBuf, StartError> {
    let missing = || StartError::NotInstalled(name.to_owned());
    let path = env.get("PATH").ok_or_else(missing)?;
    for candidate in crate::agent::path::executables(name, path) {
        let Ok(real) = canonicalize(&candidate) else {
            continue;
        };
        if real != inactive
            && (!real.ends_with("mise") || mise_which(&real, name, env).await?.is_some())
        {
            return Ok(candidate);
        }
    }
    Err(missing())
}

pub(crate) async fn resolve_provider(command: LaunchCommand) -> Result<LaunchCommand, StartError> {
    #[cfg(unix)]
    if let Some(binary) = Binary::find(&command)
        && binary.real.ends_with("mise")
        && let Some(name) = binary.resolved.file_name().and_then(|name| name.to_str())
        && name != "mise"
        && !name.starts_with('-')
        && mise_which(&binary.real, name, &command.env)
            .await?
            .is_none()
    {
        if command.program != name {
            return Err(StartError::NotInstalled(command.program));
        }
        let next = next_executable(name, &command.env, &binary.real).await?;
        return Ok(LaunchCommand {
            program: next.to_string_lossy().into_owned(),
            ..command
        });
    }
    Ok(command)
}

async fn mise_tool_name(mise: &Path, root: &Path, env: &Env) -> Option<String> {
    let output = probe(mise, &["ls", "--json", "--installed"], env, &[0]).await?;
    let tools: std::collections::BTreeMap<String, Vec<MiseInstall>> =
        serde_json::from_str(&output).ok()?;
    tools.into_iter().find_map(|(name, entries)| {
        entries
            .iter()
            .any(|entry| entry.install_path == root)
            .then_some(name)
    })
}

async fn mise_install(installation: &mut Installation, tool_name: &str, can_upgrade: bool) -> bool {
    let Some(binary) = &installation.binary else {
        return false;
    };
    let shim = binary.real.ends_with("mise");
    let looks_mise =
        shim || binary.paths().iter().any(|path| {
            ["/mise/shims/", "/mise/command-wrappers/", "/mise/installs/"]
                .iter()
                .any(|segment| {
                    has_segment(path, segment) && !has_segment(path, "/mise/installs/node/")
                })
                || [
                    "MISE_DATA_DIR",
                    "MISE_INSTALLS_DIR",
                    "MISE_INSTALL_STORE_DIR",
                    "MISE_SYSTEM_DATA_DIR",
                    "MISE_SYSTEM_INSTALLS_DIR",
                ]
                .iter()
                .filter_map(|key| installation.env.get(*key))
                .any(|root| inside(path, Path::new(root)) && !has_segment(path, "/installs/node/"))
        }) || {
            let script = wrapper(&binary.real);
            script.contains("mise exec ") || script.contains("mise x ")
        };
    if !looks_mise {
        return false;
    }

    installation.method = InstallMethod::Mise;
    installation.source = Source::None;
    if !can_upgrade {
        return true;
    }
    let env = &installation.env;
    let mise = if shim {
        Some(binary.real.clone())
    } else {
        tool("mise", env)
    };
    let Some(mise) = mise else { return true };
    if shim && binary.resolved.file_name().and_then(|name| name.to_str()) != Some(tool_name) {
        return true;
    }
    let Ok(Some(active)) = mise_which(&mise, tool_name, env).await else {
        return true;
    };
    let Some(list) = probe(
        &mise,
        &["ls", "--json", "--installed", tool_name],
        env,
        &[0],
    )
    .await
    else {
        return true;
    };
    let Ok(entries) = serde_json::from_str::<Vec<MiseInstall>>(&list) else {
        return true;
    };
    let actual = if shim { &active } else { &binary.real };
    let Some((entry, root)) = entries.into_iter().find_map(|entry| {
        let root = canonicalize(&entry.install_path).ok()?;
        inside(actual, &root).then_some((entry, root))
    }) else {
        return true;
    };
    if actual != &active
        || entry.active != Some(true)
        || entry.requested_version.as_deref() != Some("latest")
        || !(shim
            || root
                .parent()
                .is_some_and(|dir| inside(&binary.resolved, &dir.join("latest"))))
    {
        return true;
    }
    let configured = mise_tool_name(&mise, &entry.install_path, env)
        .await
        .unwrap_or_else(|| tool_name.to_owned());
    if configured.starts_with('-') {
        return true;
    }
    installation.action = Some(Action::new(
        mise,
        ["upgrade", configured.as_str()],
        "mise".into(),
        env,
    ));
    installation.source = Source::Mise(tool_name.into());
    true
}

async fn macports(binary: &Binary, env: &Env) -> Option<Option<String>> {
    let mut seen = std::collections::HashSet::new();
    for path in binary.paths() {
        for prefix in path.ancestors().skip(1) {
            let port = prefix.join("bin/port");
            if !seen.insert(port.clone()) || !is_executable_file(&port) {
                continue;
            }
            let owned = binary
                .paths()
                .into_iter()
                .filter(|path| inside(path, prefix))
                .filter_map(Path::to_str)
                .collect::<Vec<_>>();
            let mut args = vec!["provides"];
            args.extend(owned);
            let Some(result) = probe(&port, &args, env, &[0]).await else {
                return Some(None);
            };
            if let Some(name) = result.lines().find_map(|line| {
                let (_, owner) = line.split_once("is provided by: ")?;
                owner.split_whitespace().next()
            }) {
                return Some(
                    name.chars()
                        .all(|c| c.is_ascii_alphanumeric() || ".+-_".contains(c))
                        .then(|| format!("sudo port upgrade {name}")),
                );
            }
        }
    }
    None
}

fn brew_owner(real: &Path) -> Option<(PathBuf, String, bool)> {
    for ancestor in real.ancestors().skip(3) {
        let directory = ancestor.file_name()?.to_str()?;
        if matches!(directory, "Cellar" | "Caskroom") {
            let name = real.strip_prefix(ancestor).ok()?.iter().next()?.to_str()?;
            if !name
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"@_+.-".contains(&b))
            {
                return None;
            }
            return Some((
                ancestor.parent()?.into(),
                name.into(),
                directory == "Caskroom",
            ));
        }
    }
    None
}

fn npm_prefix(real: &Path, package: &str) -> Option<PathBuf> {
    let prefix = prefix_before(real, &format!("/lib/node_modules/{package}/"))?;
    (!prefix.iter().any(|part| part == "node_modules")).then_some(prefix)
}

fn absolute_home(env: &Env) -> Option<PathBuf> {
    let home = PathBuf::from(s1_provider::shell_env::home_from_env(env)?);
    home.is_absolute().then_some(home)
}

fn claude_channel(env: &Env) -> &'static str {
    let managed = if cfg!(target_os = "macos") {
        Path::new("/Library/Application Support/ClaudeCode")
    } else {
        Path::new("/etc/claude-code")
    };
    let home = super::super::path::agent_home(AgentKind::Claude, env);
    let mut files = home
        .into_iter()
        .map(|home| Path::new(&home).join("settings.json"))
        .collect::<Vec<_>>();
    files.push(managed.join("managed-settings.json"));
    if let Ok(entries) = managed.join("managed-settings.d").read_dir() {
        let mut entries = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension().is_some_and(|ext| ext == "json")
                    && path
                        .file_name()
                        .is_some_and(|name| !name.to_string_lossy().starts_with('.'))
            })
            .collect::<Vec<_>>();
        entries.sort_unstable();
        files.extend(entries);
    }
    files
        .into_iter()
        .rev()
        .find_map(|file| {
            let contents = std::fs::read(file).ok()?;
            let value: serde_json::Value = serde_json::from_slice(&contents).ok()?;
            match value.get("autoUpdatesChannel")?.as_str()? {
                "stable" => Some("stable"),
                "latest" => Some("latest"),
                other => {
                    tracing::debug!(channel = other, "unknown Claude update channel");
                    None
                }
            }
        })
        .unwrap_or("latest")
}

fn native(kind: AgentKind, binary: &Binary, env: &Env, custom: bool) -> Option<(Action, Source)> {
    let real = &binary.real;
    let mut env = env.clone();
    let (args, source, key): (&[&str], _, _) = match kind {
        AgentKind::Claude if has_segment(real, "/claude/versions/") && !is_wrapper(real) => {
            let root = prefix_before(real, "/versions/")?;
            (&["update"], Source::Claude(claude_channel(&env)), root)
        }
        AgentKind::Codex => {
            let home = prefix_before(real, "/packages/standalone/")?;
            env.insert("CODEX_HOME".into(), home.to_string_lossy().into_owned());
            (&["update"], Source::Codex, home)
        }
        AgentKind::Opencode if real.ends_with(".opencode/bin/opencode") && !is_wrapper(real) => {
            let home = prefix_before(real, "/.opencode/bin/")?;
            env.insert("HOME".into(), home.to_string_lossy().into_owned());
            (&["upgrade", "--method", "curl"], Source::Registry, home)
        }
        AgentKind::Pi if !custom && !has_segment(real, "/node_modules/") => {
            (&["update", "--self"], Source::Registry, real.clone())
        }
        AgentKind::Agy if !is_wrapper(real) => {
            let home = absolute_home(&env)?;
            let home = canonicalize(&home).unwrap_or(home);
            if real != &home.join(".local/bin/agy") {
                return None;
            }
            env.retain(|key, _| !key.eq_ignore_ascii_case("AGY_CLI_DISABLE_AUTO_UPDATE"));
            (&["update"], Source::Agy, real.clone())
        }
        AgentKind::Grok if !is_wrapper(real) => {
            let home = prefix_before(real, "/downloads/")?;
            let build = real.file_name()?.to_str()?;
            if !["agent-host-", "grok-"]
                .iter()
                .any(|prefix| build.starts_with(prefix))
            {
                return None;
            }
            env.insert("GROK_HOME".into(), home.to_string_lossy().into_owned());
            env.retain(|key, _| !key.eq_ignore_ascii_case("GROK_DISABLE_AUTOUPDATER"));
            (&["update"], Source::Grok, home)
        }
        AgentKind::Acp
        | AgentKind::Agy
        | AgentKind::Claude
        | AgentKind::Dsh
        | AgentKind::Fake
        | AgentKind::Grok
        | AgentKind::Opencode
        | AgentKind::Pi => return None,
    };
    Some((
        Action::new(
            binary.resolved.clone(),
            args.iter().copied(),
            format!("native:{kind}:{}", key.display()),
            &env,
        ),
        source,
    ))
}

impl Installation {
    async fn package_manager(&mut self, binary: &Binary, package: &str, custom: bool) -> bool {
        let env = &self.env;
        if let Some(manager) = global_layout(binary, package, env) {
            let (program, mut args, method, source) = manager.command(package);
            self.method = method;
            self.source = source;
            if custom
                && !matches!(manager, GlobalManager::Volta)
                && !has_segment(&binary.real, &format!("/node_modules/{package}/"))
                && !wrapper(&binary.real).contains(&format!("/node_modules/{package}/"))
            {
                return true;
            }
            if let Some(executable) = tool(program, env) {
                if matches!(manager, GlobalManager::Pnpm)
                    && probe(&executable, &["--version"], env, &[0])
                        .await
                        .and_then(|text| super::version(&text))
                        .is_some_and(|version| version >= semver::Version::new(10, 4, 0))
                {
                    args.insert(2, format!("--allow-build={package}"));
                }
                self.action = Some(Action::new(
                    executable,
                    args,
                    format!("{program}-global"),
                    env,
                ));
            }
            return true;
        }
        let Some(prefix) = npm_prefix(&binary.real, package) else {
            return false;
        };
        self.method = InstallMethod::Npm;
        self.action = tool("npm", env).map(|npm| {
            Action::new(
                npm,
                [
                    "install",
                    "-g",
                    "--prefix",
                    &prefix.to_string_lossy(),
                    &format!("--allow-scripts={package}"),
                    &format!("{package}@latest"),
                ],
                format!("npm-global:{}", prefix.display()),
                env,
            )
        });
        self.source = Source::Npm(prefix);
        true
    }

    async fn homebrew(&mut self, kind: AgentKind, prefix: PathBuf, name: String, cask: bool) {
        self.method = InstallMethod::Homebrew;
        self.source = Source::None;
        if kind == AgentKind::Agy {
            return;
        }
        let env = &self.env;
        let local_brew = prefix.join("bin/brew");
        let brew = if is_executable_file(&local_brew) {
            Some(local_brew)
        } else {
            tool("brew", env)
        };
        if let Some(brew) = brew
            && probe(&brew, &["--prefix"], env, &[0])
                .await
                .and_then(|text| canonicalize(text.trim()).ok())
                .as_ref()
                == Some(&prefix)
        {
            let mut args = vec!["upgrade"];
            if cask {
                args.push("--cask");
            }
            args.push(&name);
            self.action = Some(Action::new(
                brew,
                args,
                format!("brew:{}", prefix.display()),
                env,
            ));
            self.source = Source::Brew { name, cask };
        }
    }

    pub async fn resolve(
        kind: AgentKind,
        command: &LaunchCommand,
        version: Option<&semver::Version>,
        custom: bool,
    ) -> Self {
        let mut installation = Self {
            binary: Binary::find(command),
            method: InstallMethod::Unknown,
            package: package(kind, version),
            action: None,
            source: match kind {
                AgentKind::Agy => Source::Agy,
                AgentKind::Acp | AgentKind::Fake => Source::None,
                AgentKind::Claude
                | AgentKind::Codex
                | AgentKind::Dsh
                | AgentKind::Grok
                | AgentKind::Pi
                | AgentKind::Opencode => Source::Registry,
            },
            manual_command: None,
            env: command.env.clone(),
        };
        let can_upgrade = match kind {
            AgentKind::Claude | AgentKind::Codex | AgentKind::Grok | AgentKind::Pi => true,
            AgentKind::Opencode => version.is_some_and(|version| version.major >= 2),
            AgentKind::Agy | AgentKind::Dsh => false,
            AgentKind::Acp | AgentKind::Fake => return installation,
        };
        if mise_install(&mut installation, kind.as_str(), can_upgrade).await {
            return installation;
        }
        let Some(binary) = installation.binary.clone() else {
            return installation;
        };
        let env = &installation.env;
        if binary
            .paths()
            .iter()
            .any(|path| path.starts_with("/nix/store"))
        {
            installation.method = InstallMethod::Nix;
            return installation;
        }
        if let Some(manual_command) = macports(&binary, env).await {
            installation.method = InstallMethod::MacPorts;
            installation.manual_command = manual_command;
            return installation;
        }
        if let Some(package) = installation.package
            && installation.package_manager(&binary, package, custom).await
        {
            return installation;
        }
        if let Some((prefix, name, cask)) = brew_owner(&binary.real) {
            installation.homebrew(kind, prefix, name, cask).await;
            return installation;
        }
        if !has_segment(&binary.real, "/node_modules/")
            && let Some((action, source)) = native(kind, &binary, &installation.env, custom)
        {
            installation.method = InstallMethod::Native;
            installation.action = Some(action);
            installation.source = source;
        }
        installation
    }
}

#[cfg(any(test, feature = "fake-agent"))]
impl Installation {
    pub fn with_fake(mut self, id: &str) -> Self {
        let launch = s1_provider::fake::maintenance::update(self.env.clone());
        self.method = InstallMethod::Native;
        self.action = Some(Action::new(
            launch.program.into(),
            launch.args,
            format!("fake:{id}"),
            &launch.env,
        ));
        self
    }
}
