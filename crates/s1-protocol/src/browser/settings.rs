use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use url::Url;

use crate::ProjectId;

pub const DEFAULT_PROFILE: &str = "default";
pub const INCOGNITO: &str = "incognito";
pub const MAX_PROFILES: usize = 24;

crate::string_enum! {
    #[derive(Default)]
    pub enum LinkTarget {
        #[default] App => "app",
        System => "system"
    }
}
crate::string_enum! {
    #[derive(Default)]
    pub enum SearchEngine {
        #[default] Google => "google",
        DuckDuckGo => "duckduckgo",
        Bing => "bing",
        Brave => "brave",
        Kagi => "kagi",
        Ecosia => "ecosia",
        Custom => "custom"
    }
}
crate::string_enum! {
    #[derive(Default)]
    pub enum Appearance {
        #[default] System => "system",
        Light => "light",
        Dark => "dark"
    }
}
crate::string_enum! {
    #[derive(Default)]
    pub enum Viewport {
        #[default] Fill => "fill",
        Phone => "phone",
        Tablet => "tablet",
        Desktop => "desktop"
    }
}
crate::string_enum! {
    #[derive(Default)]
    pub enum BrowserSource {
        #[default] Automatic => "automatic",
        Managed => "managed",
        Executable => "executable",
        Connected => "connected",
        Disabled => "disabled"
    }
}

crate::string_enum! {
    pub enum BrowserIssue {
        NotInstalled => "not_installed",
        InvalidPath => "invalid_path",
        MissingLibraries => "missing_libraries",
        ConnectionFailed => "connection_failed",
        Disabled => "disabled",
        LaunchFailed => "launch_failed"
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum RuntimeAction {
    Status,
    Install,
    Remove,
    Test { endpoint: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeStatus {
    pub source: BrowserSource,
    pub candidates: Vec<String>,
    pub location: Option<String>,
    pub installed: bool,
    pub previous_version: Option<String>,
    pub version: String,
    pub issue: Option<BrowserIssue>,
    pub missing: Vec<String>,
}

pub fn debug_endpoint(address: &str) -> Option<Url> {
    let url = Url::parse(address).ok()?;
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let path = (url.scheme() == "http" && url.path() == "/")
        || (url.scheme() == "ws" && url.path().starts_with("/devtools/browser/"));
    (loopback
        && path
        && url.port().is_some_and(|port| port > 0)
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && address.len() <= 2048
        && !address.chars().any(char::is_control))
    .then_some(url)
}

impl Viewport {
    pub fn size(self, width: u32, height: u32) -> (u32, u32) {
        match self {
            Self::Fill => (width.clamp(160, 3840), height.clamp(120, 2160)),
            Self::Phone => (390, 844),
            Self::Tablet => (768, 1024),
            Self::Desktop => (1440, 900),
        }
    }
}

pub const ZOOM_LEVELS: &[u16] = &[50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserSettings {
    pub agent_access: bool,
    pub project_access: BTreeMap<ProjectId, bool>,
    pub profiles: Vec<Profile>,
    pub default_profile: String,
    pub link_target: LinkTarget,
    pub search_engine: SearchEngine,
    pub custom_search_url: String,
    pub viewport: Viewport,
    pub zoom: u16,
    pub appearance: Appearance,
    pub source: BrowserSource,
    pub executable: String,
    pub endpoint: String,
}

impl Default for BrowserSettings {
    fn default() -> Self {
        Self {
            agent_access: true,
            project_access: BTreeMap::new(),
            profiles: vec![],
            default_profile: INCOGNITO.into(),
            link_target: LinkTarget::App,
            search_engine: SearchEngine::Google,
            custom_search_url: String::new(),
            viewport: Viewport::Fill,
            zoom: 100,
            appearance: Appearance::System,
            source: BrowserSource::Automatic,
            executable: String::new(),
            endpoint: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BrowserPatch {
    AgentAccess {
        enabled: bool,
    },
    ProjectAccess {
        project_id: ProjectId,
        enabled: Option<bool>,
    },
    AddProfile {
        name: String,
    },
    RenameProfile {
        id: String,
        name: String,
    },
    RemoveProfile {
        id: String,
    },
    DefaultProfile {
        id: String,
    },
    LinkTarget {
        target: LinkTarget,
    },
    Search {
        engine: SearchEngine,
        url: Option<String>,
    },
    Viewport {
        viewport: Viewport,
    },
    Zoom {
        zoom: u16,
    },
    Appearance {
        appearance: Appearance,
    },
    Source {
        source: BrowserSource,
        value: Option<String>,
    },
}

pub fn read_settings<'de, D: Deserializer<'de>>(d: D) -> Result<BrowserSettings, D::Error> {
    let raw = serde_json::Value::deserialize(d)?;
    let legacy = raw.get("source").is_none() && raw.get("recording_fps").is_some();
    let mut settings = BrowserSettings::deserialize(raw).map_err(D::Error::custom)?;
    settings.validate().map_err(D::Error::custom)?;
    if legacy {
        settings.default_profile = INCOGNITO.into();
    }
    Ok(settings)
}

impl BrowserSettings {
    pub fn allows_agent(&self, project: &ProjectId) -> bool {
        self.source != BrowserSource::Disabled
            && self
                .project_access
                .get(project)
                .copied()
                .unwrap_or(self.agent_access)
    }

    pub fn has_profile(&self, id: &str) -> bool {
        matches!(id, DEFAULT_PROFILE | INCOGNITO) || self.profiles.iter().any(|p| p.id == id)
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.source == BrowserSource::Connected && debug_endpoint(&self.endpoint).is_none() {
            return Err("endpoint");
        }
        if self.source == BrowserSource::Executable {
            let bytes = self.executable.as_bytes();
            let absolute = self.executable.starts_with('/')
                || (bytes.len() >= 3
                    && bytes[0].is_ascii_alphabetic()
                    && bytes[1] == b':'
                    && matches!(bytes[2], b'/' | b'\\'));
            if !absolute || bytes.len() > 4096 || self.executable.chars().any(char::is_control) {
                return Err("executable");
            }
        }
        if !ZOOM_LEVELS.contains(&self.zoom) {
            return Err("zoom");
        }
        if self.profiles.len() > MAX_PROFILES || !self.has_profile(&self.default_profile) {
            return Err("default_profile");
        }
        let mut ids = HashSet::from([DEFAULT_PROFILE, INCOGNITO]);
        let mut names = HashSet::from([DEFAULT_PROFILE.to_owned(), INCOGNITO.to_owned()]);
        for p in &self.profiles {
            if p.id.is_empty()
                || p.id.len() > 64
                || !p
                    .id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                || !ids.insert(&p.id)
                || p.name.is_empty()
                || p.name != p.name.trim()
                || p.name.chars().count() > 48
                || p.name.chars().any(char::is_control)
                || !names.insert(p.name.to_lowercase())
            {
                return Err("profile");
            }
        }
        let template = &self.custom_search_url;
        if self.search_engine == SearchEngine::Custom || !template.is_empty() {
            let parsed = web_url(template).ok_or("custom_search_url")?;
            if template.len() > 2048
                || template.matches("%s").count() != 1
                || !parsed[url::Position::BeforePath..].contains("%s")
            {
                return Err("custom_search_url");
            }
        }
        Ok(())
    }

    #[cfg(feature = "ids")]
    pub fn apply(&mut self, patch: BrowserPatch) -> Result<(), &'static str> {
        self.change(patch, Some(ulid::Ulid::generate().to_string()))
    }

    pub(crate) fn change(
        &mut self,
        patch: BrowserPatch,
        new_profile: Option<String>,
    ) -> Result<(), &'static str> {
        let mut next = self.clone();
        match patch {
            BrowserPatch::AgentAccess { enabled } => next.agent_access = enabled,
            BrowserPatch::ProjectAccess {
                project_id,
                enabled,
            } => match enabled {
                None => {
                    next.project_access.remove(&project_id);
                }
                Some(value) => {
                    next.project_access.insert(project_id, value);
                }
            },
            BrowserPatch::AddProfile { name } => next.profiles.push(Profile {
                id: new_profile.ok_or("profile")?,
                name: name.trim().into(),
            }),
            BrowserPatch::RenameProfile { id, name } => {
                next.profiles
                    .iter_mut()
                    .find(|p| p.id == id)
                    .ok_or("profile")?
                    .name = name.trim().into();
            }
            BrowserPatch::RemoveProfile { id } => {
                let i = next
                    .profiles
                    .iter()
                    .position(|p| p.id == id)
                    .ok_or("profile")?;
                next.profiles.remove(i);
                if next.default_profile == id {
                    next.default_profile = INCOGNITO.into();
                }
            }
            BrowserPatch::DefaultProfile { id } => next.default_profile = id,
            BrowserPatch::LinkTarget { target } => next.link_target = target,
            BrowserPatch::Search { engine, url } => {
                if let Some(url) = url {
                    next.custom_search_url = url.trim().into();
                }
                next.search_engine = engine;
            }
            BrowserPatch::Viewport { viewport } => next.viewport = viewport,
            BrowserPatch::Zoom { zoom } => next.zoom = zoom,
            BrowserPatch::Appearance { appearance } => next.appearance = appearance,
            BrowserPatch::Source { source, value } => {
                next.source = source;
                next.endpoint.clear();
                next.executable.clear();
                match source {
                    BrowserSource::Executable => {
                        next.executable = value.ok_or("executable")?.trim().into()
                    }
                    BrowserSource::Connected => {
                        next.endpoint = value.ok_or("endpoint")?.trim().into()
                    }
                    BrowserSource::Automatic | BrowserSource::Managed | BrowserSource::Disabled => {
                        if value.is_some() {
                            return Err("value");
                        }
                    }
                }
            }
        }
        next.validate()?;
        *self = next;
        Ok(())
    }

    pub fn address(&self, input: &str) -> Option<Url> {
        let input = input.trim();
        if input.is_empty() || input.len() > 8192 || input.chars().any(char::is_control) {
            return None;
        }
        if input.contains("://") {
            return web_url(input);
        }
        if !input.chars().any(char::is_whitespace) {
            let candidate = web_url(&format!("https://{input}"));
            if let Some(mut url) = candidate {
                if is_loopback(&url) {
                    url.set_scheme("http").ok()?;
                    return Some(url);
                }
                if url
                    .host_str()
                    .is_some_and(|s| s.contains('.') || s.contains(':'))
                    || url.port().is_some()
                {
                    return Some(url);
                }
            }
            if input.contains(':') || input.contains('@') || input.starts_with('/') {
                return None;
            }
        }
        let template = match self.search_engine {
            SearchEngine::Google => "https://www.google.com/search?q=%s",
            SearchEngine::DuckDuckGo => "https://duckduckgo.com/?q=%s",
            SearchEngine::Bing => "https://www.bing.com/search?q=%s",
            SearchEngine::Brave => "https://search.brave.com/search?q=%s",
            SearchEngine::Kagi => "https://kagi.com/search?q=%s",
            SearchEngine::Ecosia => "https://www.ecosia.org/search?q=%s",
            SearchEngine::Custom => &self.custom_search_url,
        };
        let query = url::form_urlencoded::byte_serialize(input.as_bytes()).collect::<String>();
        web_url(&template.replace("%s", &query))
    }
}

pub fn web_url(input: &str) -> Option<Url> {
    let url = Url::parse(input).ok()?;
    (matches!(url.scheme(), "https" | "http")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && !input.chars().any(char::is_control))
    .then_some(url)
}

pub fn is_loopback(url: &Url) -> bool {
    use url::Host;
    match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback() || ip.is_unspecified(),
        Some(Host::Ipv6(ip)) => ip.is_loopback() || ip.is_unspecified(),
        Some(Host::Domain(host)) => host == "localhost" || host.ends_with(".localhost"),
        None => false,
    }
}
