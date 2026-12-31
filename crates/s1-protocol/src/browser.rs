mod forward;
pub use forward::*;
mod settings;
pub use settings::*;

use crate::ids::{BrowserId, ThreadId};
use serde::{Deserialize, Serialize};

crate::string_enum! {
    pub enum Navigation {
        Back => "back",
        Forward => "forward",
        Reload => "reload",
        HardReload => "hard_reload",
        Stop => "stop"
    }
}

crate::string_enum! {
    pub enum PointerPhase {
        Move => "move",
        Down => "down",
        Up => "up"
    }
}

crate::string_enum! {
    #[derive(Default)]
    pub enum MouseButton {
        #[default] None => "none",
        Left => "left",
        Middle => "middle",
        Right => "right"
    }
}

crate::string_enum! {
    pub enum LogKind {
        Console => "console",
        Warning => "warning",
        Error => "error",
        Network => "network"
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogLine {
    pub kind: LogKind,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub tab_id: BrowserId,
    pub thread_id: ThreadId,
    pub profile: Option<String>,
    pub title: String,
    pub url: String,
    pub loading: bool,
    pub failure: Option<String>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub viewport: Viewport,
    pub width: u32,
    pub height: u32,
    pub zoom: u16,
    pub pixel_ratio: u32,
    pub appearance: Appearance,
    pub document: u64,
    pub dialog: Option<String>,
    pub prompt: Option<String>,
    pub closed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenParams {
    pub thread_id: ThreadId,
    pub address: String,
    pub profile: Option<String>,
    pub pixel_ratio: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inspection {
    pub rect: Rect,
    pub tag: String,
    pub name: String,
    pub selector: String,
    pub styles: String,
    pub scroll_x: f64,
    pub scroll_y: f64,
    #[serde(default)]
    pub fixed: bool,
    #[serde(default)]
    pub ancestor: u8,
    pub png: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_keep_loopback_on_host_and_use_configured_search() {
        let mut settings = BrowserSettings::default();
        for input in [
            "127.0.0.1:5173",
            "localhost:5173",
            "[::1]:5173",
            "0.0.0.0:5173",
        ] {
            assert_eq!(settings.address(input).unwrap().scheme(), "http");
        }
        assert_eq!(
            settings.address("example.org/docs").unwrap().as_str(),
            "https://example.org/docs"
        );
        for input in [
            "file:///tmp/file",
            "chrome://version",
            "javascript:alert(1)",
            "https://alice:secret@example.org/",
        ] {
            assert!(settings.address(input).is_none());
        }
        settings
            .apply(BrowserPatch::Search {
                engine: SearchEngine::Custom,
                url: Some("https://example.org/?q=%s".into()),
            })
            .unwrap();
        assert_eq!(
            settings
                .address("a&b 中文")
                .unwrap()
                .query_pairs()
                .next()
                .unwrap()
                .1,
            "a&b 中文"
        );
        assert!(
            settings
                .apply(BrowserPatch::Search {
                    engine: SearchEngine::Custom,
                    url: Some("https://%s.example.org/".into())
                })
                .is_err()
        );
    }

    #[test]
    fn profile_edits_and_access_overrides_are_scoped_and_reversible() {
        let mut settings = BrowserSettings::default();
        let project = crate::ProjectId::from_raw("p");
        settings
            .apply(BrowserPatch::ProjectAccess {
                project_id: project.clone(),
                enabled: Some(false),
            })
            .unwrap();
        assert!(!settings.allows_agent(&project));
        assert!(settings.allows_agent(&"other".into()));
        settings
            .apply(BrowserPatch::ProjectAccess {
                project_id: project.clone(),
                enabled: None,
            })
            .unwrap();
        assert!(settings.allows_agent(&project));
        settings
            .apply(BrowserPatch::AddProfile {
                name: " Work ".into(),
            })
            .unwrap();
        assert!(
            settings
                .apply(BrowserPatch::AddProfile {
                    name: "work".into()
                })
                .is_err()
        );
        let id = settings.profiles[0].id.clone();
        settings
            .apply(BrowserPatch::DefaultProfile { id: id.clone() })
            .unwrap();
        settings
            .apply(BrowserPatch::RenameProfile {
                id: id.clone(),
                name: "Staging".into(),
            })
            .unwrap();
        assert_eq!(settings.default_profile, id);
        settings.apply(BrowserPatch::RemoveProfile { id }).unwrap();
        assert_eq!(settings, BrowserSettings::default());
    }

    #[test]
    fn malformed_persisted_settings_are_rejected() {
        for browser in [
            serde_json::json!({"source":"unknown"}),
            serde_json::json!({"source":"connected","endpoint":"https://example.org"}),
            serde_json::json!({"source":"connected","endpoint":"http://alice:token@localhost:9222"}),
            serde_json::json!({"source":"executable","executable":"relative/path"}),
            serde_json::json!({"profiles":[{"id":"../bad","name":"X"}]}),
            serde_json::json!({"default_profile":"deleted"}),
            serde_json::json!({"zoom":0}),
            serde_json::json!({"link_target":"somewhere"}),
        ] {
            assert!(
                serde_json::from_value::<crate::Settings>(serde_json::json!({"browser": browser}))
                    .is_err()
            );
        }
    }

    #[test]
    fn legacy_personal_profiles_do_not_become_the_agent_default() {
        let settings = serde_json::from_value::<crate::Settings>(serde_json::json!({
            "browser":{"profiles":[{"id":"work","name":"Work"}],"default_profile":"work","recording_fps":"30"}
        })).unwrap().browser;
        assert_eq!(settings.default_profile, INCOGNITO);
        assert!(settings.has_profile("work"));
    }

    #[test]
    fn switching_sources_clears_the_connection_and_disabling_overrides_project_access() {
        let mut settings = BrowserSettings::default();
        let project = crate::ProjectId::from_raw("project");
        settings
            .apply(BrowserPatch::Source {
                source: BrowserSource::Connected,
                value: Some("http://localhost:9222".into()),
            })
            .unwrap();
        settings
            .apply(BrowserPatch::ProjectAccess {
                project_id: project.clone(),
                enabled: Some(true),
            })
            .unwrap();
        settings
            .apply(BrowserPatch::Source {
                source: BrowserSource::Disabled,
                value: None,
            })
            .unwrap();
        assert!(!settings.allows_agent(&project));
        assert!(settings.endpoint.is_empty());
        assert!(
            settings
                .apply(BrowserPatch::Source {
                    source: BrowserSource::Connected,
                    value: Some("http://0.0.0.0:9222".into())
                })
                .is_err()
        );
        assert_eq!(settings.source, BrowserSource::Disabled);
    }
}
