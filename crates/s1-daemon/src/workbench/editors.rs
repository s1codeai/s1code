use std::path::{Path, PathBuf};
use std::process::Stdio;

use s1_protocol::workbench::{EditorInfo, EditorKind};
use s1_protocol::{ErrorCode, RpcError};

use crate::agent::path::find_executable;

struct Spec {
    kind: EditorKind,
    apps: &'static [&'static str],
    clis: &'static [&'static str],
}

const SPECS: &[Spec] = &[
    Spec {
        kind: EditorKind::Cursor,
        apps: &["Cursor.app"],
        clis: &["cursor"],
    },
    Spec {
        kind: EditorKind::Vscode,
        apps: &["Visual Studio Code.app"],
        clis: &["code"],
    },
    Spec {
        kind: EditorKind::Zed,
        apps: &["Zed.app"],
        clis: &["zed"],
    },
    Spec {
        kind: EditorKind::Windsurf,
        apps: &["Windsurf.app"],
        clis: &["windsurf"],
    },
    Spec {
        kind: EditorKind::Xcode,
        apps: &["Xcode.app"],
        clis: &[],
    },
    Spec {
        kind: EditorKind::Sublime,
        apps: &["Sublime Text.app"],
        clis: &["subl"],
    },
    Spec {
        kind: EditorKind::Intellij,
        apps: &[
            "IntelliJ IDEA.app",
            "IntelliJ IDEA Ultimate.app",
            "IntelliJ IDEA CE.app",
        ],
        clis: &["idea"],
    },
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detected {
    pub app: Option<PathBuf>,
    pub cli: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
}

pub struct Locator {
    app_dirs: Vec<PathBuf>,
    path_env: Option<String>,
}

impl Locator {
    pub fn new(home: Option<&Path>, path_env: Option<&str>) -> Self {
        let mut app_dirs = vec![PathBuf::from("/Applications")];
        if let Some(home) = home {
            app_dirs.push(home.join("Applications"));
        }
        Self {
            app_dirs,
            path_env: path_env.map(str::to_owned),
        }
    }

    pub fn system(path_env: Option<&str>) -> Self {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        Self::new(home.as_deref(), path_env)
    }

    fn app(&self, names: &[&str]) -> Option<PathBuf> {
        names.iter().find_map(|name| {
            self.app_dirs
                .iter()
                .map(|dir| dir.join(name))
                .find(|path| path.is_dir())
        })
    }

    fn cli(&self, names: &[&str]) -> Option<PathBuf> {
        let path = self.path_env.as_deref()?;
        names
            .iter()
            .find_map(|name| find_executable(name, Some(path)))
    }

    pub fn detect(&self, kind: EditorKind) -> Option<Detected> {
        if matches!(kind, EditorKind::Finder | EditorKind::Terminal) {
            return (cfg!(target_os = "macos") || cfg!(target_os = "windows"))
                .then(Detected::default);
        }
        let spec = SPECS.iter().find(|spec| spec.kind == kind)?;
        let detected = Detected {
            app: self.app(spec.apps),
            cli: self.cli(spec.clis),
        };
        (detected.app.is_some() || detected.cli.is_some()).then_some(detected)
    }

    pub fn list(&self) -> Vec<EditorInfo> {
        EditorKind::ALL
            .iter()
            .copied()
            .filter(|kind| self.detect(*kind).is_some())
            .map(|kind| EditorInfo {
                id: kind.as_str().to_owned(),
                kind,
            })
            .collect()
    }
}

fn text(path: &Path) -> String {
    path.display().to_string()
}

fn located(file: &Path, line: Option<u32>) -> String {
    match line {
        Some(line) => format!("{}:{line}", file.display()),
        None => text(file),
    }
}

fn open_with(app: &Path, target: &Path) -> Launch {
    Launch {
        program: PathBuf::from("open"),
        args: vec!["-a".into(), text(app), text(target)],
    }
}

pub fn command(
    kind: EditorKind,
    detected: &Detected,
    root: &Path,
    file: Option<&Path>,
    line: Option<u32>,
) -> Option<Launch> {
    let open = PathBuf::from("open");
    match kind {
        EditorKind::Finder => {
            if cfg!(target_os = "windows") {
                let args = match file {
                    Some(file) => vec![format!("/select,{}", text(file))],
                    None => vec![text(root)],
                };
                return Some(Launch {
                    program: PathBuf::from("explorer.exe"),
                    args,
                });
            }
            let args = match file {
                Some(file) => vec!["-R".into(), text(file)],
                None => vec![text(root)],
            };
            return Some(Launch {
                program: open,
                args,
            });
        }
        EditorKind::Terminal => {
            let dir = file.and_then(Path::parent).unwrap_or(root);
            if cfg!(target_os = "windows") {
                return Some(Launch {
                    program: PathBuf::from("cmd.exe"),
                    args: vec![
                        "/C".into(),
                        "start".into(),
                        "".into(),
                        "powershell.exe".into(),
                        "-NoExit".into(),
                        "-Command".into(),
                        format!(
                            "Set-Location -LiteralPath '{}'",
                            text(dir).replace('\'', "''")
                        ),
                    ],
                });
            }
            return Some(Launch {
                program: open,
                args: vec!["-a".into(), "Terminal".into(), text(dir)],
            });
        }
        EditorKind::Cursor
        | EditorKind::Vscode
        | EditorKind::Zed
        | EditorKind::Windsurf
        | EditorKind::Xcode
        | EditorKind::Sublime
        | EditorKind::Intellij => {}
    }
    let Some(cli) = detected.cli.clone() else {
        let app = detected.app.as_deref()?;
        return Some(open_with(app, file.unwrap_or(root)));
    };
    let args = match (kind, file) {
        (_, None) => vec![text(root)],
        (EditorKind::Cursor | EditorKind::Vscode | EditorKind::Windsurf, Some(file)) => {
            vec![text(root), "--goto".into(), located(file, line)]
        }
        (EditorKind::Intellij, Some(file)) => match line {
            Some(line) => vec![text(root), "--line".into(), line.to_string(), text(file)],
            None => vec![text(root), text(file)],
        },
        (_, Some(file)) => vec![text(root), located(file, line)],
    };
    Some(Launch { program: cli, args })
}

fn unavailable(kind: EditorKind) -> RpcError {
    RpcError::new(ErrorCode::NotFound)
        .with("kind", "editor")
        .with("id", kind.as_str())
}

pub fn spawn(launch: Launch, path_env: Option<&str>, kind: EditorKind) -> Result<(), RpcError> {
    let mut command = tokio::process::Command::new(&launch.program);
    command
        .args(&launch.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(path) = path_env {
        command.env("PATH", path);
    }
    let mut child = command.spawn().map_err(|_| unavailable(kind))?;
    tokio::spawn(async move {
        let _ = child.wait().await;
    });
    Ok(())
}

pub fn launch_for(
    locator: &Locator,
    kind: EditorKind,
    root: &Path,
    file: Option<&Path>,
    line: Option<u32>,
) -> Result<Launch, RpcError> {
    let detected = locator.detect(kind).ok_or_else(|| unavailable(kind))?;
    command(kind, &detected, root, file, line).ok_or_else(|| unavailable(kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(launch: &Launch) -> Vec<&str> {
        launch.args.iter().map(String::as_str).collect()
    }

    #[test]
    fn cli_editors_open_the_workspace_and_jump_to_the_line() {
        let root = Path::new("/ws");
        let file = Path::new("/ws/src/a.rs");
        let cli = Detected {
            app: None,
            cli: Some(PathBuf::from("/bin/code")),
        };
        let launch = command(EditorKind::Vscode, &cli, root, Some(file), Some(7)).unwrap();
        assert_eq!(launch.program, PathBuf::from("/bin/code"));
        assert_eq!(args(&launch), vec!["/ws", "--goto", "/ws/src/a.rs:7"]);
        let zed = command(EditorKind::Zed, &cli, root, Some(file), None).unwrap();
        assert_eq!(args(&zed), vec!["/ws", "/ws/src/a.rs"]);
        let idea = command(EditorKind::Intellij, &cli, root, Some(file), Some(3)).unwrap();
        assert_eq!(args(&idea), vec!["/ws", "--line", "3", "/ws/src/a.rs"]);
        let folder = command(EditorKind::Cursor, &cli, root, None, None).unwrap();
        assert_eq!(args(&folder), vec!["/ws"]);
    }

    #[test]
    fn app_only_editors_use_open_and_finder_reveals() {
        let root = Path::new("/ws");
        let file = Path::new("/ws/a.rs");
        let app = Detected {
            app: Some(PathBuf::from("/Applications/Xcode.app")),
            cli: None,
        };
        let launch = command(EditorKind::Xcode, &app, root, Some(file), Some(2)).unwrap();
        assert_eq!(launch.program, PathBuf::from("open"));
        assert_eq!(
            args(&launch),
            vec!["-a", "/Applications/Xcode.app", "/ws/a.rs"]
        );
        let none = Detected::default();
        let reveal = command(EditorKind::Finder, &none, root, Some(file), None).unwrap();
        let term = command(EditorKind::Terminal, &none, root, Some(file), None).unwrap();
        #[cfg(windows)]
        {
            assert_eq!(reveal.program, PathBuf::from("explorer.exe"));
            assert_eq!(args(&reveal), vec!["/select,/ws/a.rs"]);
            assert_eq!(term.program, PathBuf::from("cmd.exe"));
        }
        #[cfg(not(windows))]
        {
            assert_eq!(args(&reveal), vec!["-R", "/ws/a.rs"]);
            assert_eq!(args(&term), vec!["-a", "Terminal", "/ws"]);
        }
        assert!(command(EditorKind::Zed, &none, root, None, None).is_none());
    }

    #[test]
    fn detection_finds_apps_in_home_applications_and_executable_clis_on_path() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("Applications/Zed.app")).unwrap();
        let bin = tempfile::tempdir().unwrap();
        std::fs::write(bin.path().join("subl"), "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(bin.path().join("cursor"), "").unwrap();
            std::fs::set_permissions(
                bin.path().join("subl"),
                std::fs::Permissions::from_mode(0o755),
            )
            .unwrap();
        }
        let path = bin.path().display().to_string();
        let locator = Locator {
            app_dirs: vec![home.path().join("Applications")],
            path_env: Some(path),
        };
        let kinds: Vec<EditorKind> = locator.list().iter().map(|e| e.kind).collect();
        assert!(kinds.contains(&EditorKind::Zed));
        assert!(kinds.contains(&EditorKind::Sublime));
        assert!(!kinds.contains(&EditorKind::Cursor));
        if cfg!(target_os = "macos") {
            assert!(kinds.contains(&EditorKind::Finder));
            assert!(kinds.contains(&EditorKind::Terminal));
        }
    }
}
