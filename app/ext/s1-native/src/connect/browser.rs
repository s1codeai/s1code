use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

#[cfg(any(target_os = "macos", test))]
const MAC_BROWSERS: &[&str] = &[
    "com.apple.Safari",
    "com.apple.SafariTechnologyPreview",
    "com.google.Chrome",
    "com.google.Chrome.beta",
    "com.microsoft.edgemac",
    "org.mozilla.firefox",
    "com.brave.Browser",
    "company.thebrowser.Browser",
    "com.vivaldi.Vivaldi",
    "com.operasoftware.Opera",
    "org.chromium.Chromium",
    "app.zen-browser.zen",
];

#[cfg(any(target_os = "macos", test))]
fn recent<'a>(order: &'a str, allowed: &[&str]) -> Option<&'a str> {
    order.lines().find(|id| allowed.contains(id))
}

#[cfg(target_os = "macos")]
fn probe() -> Command {
    let mut cmd = Command::new("/usr/bin/osascript");
    cmd.args(["-l", "JavaScript", "-e", include_str!("browser.jxa")]);
    cmd
}

#[cfg(windows)]
fn probe() -> Command {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut cmd = Command::new(
        std::path::PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
    );
    cmd.creation_flags(s1_protocol::platform::BACKGROUND_PROCESS_FLAGS);
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        include_str!("browser.ps1"),
    ]);
    cmd
}

async fn launch(url: &str) -> std::io::Result<bool> {
    let output = probe().kill_on_drop(true).output().await?;
    if !output.status.success() {
        return Err(std::io::Error::other(format!(
            "browser lookup exited with {}",
            output.status
        )));
    }
    let order = String::from_utf8_lossy(&output.stdout);
    #[cfg(target_os = "macos")]
    {
        let Some(id) = recent(&order, MAC_BROWSERS) else {
            return Ok(false);
        };
        Ok(Command::new("/usr/bin/open")
            .args(["-b", id, url])
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .status()
            .await?
            .success())
    }
    #[cfg(windows)]
    {
        let path = std::path::Path::new(order.trim());
        if !path.is_absolute() || !path.is_file() {
            return Ok(false);
        }
        Command::new(path).arg(url).stderr(Stdio::null()).spawn()?;
        Ok(true)
    }
}

pub async fn open(url: String) -> bool {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return false;
    }
    let result = super::perform(async move {
        Ok(tokio::time::timeout(Duration::from_secs(4), launch(&url)).await)
    })
    .await;
    match result {
        Ok(Ok(Ok(opened))) => opened,
        error => {
            eprintln!("Connect browser lookup failed, using the system browser: {error:?}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_the_frontmost_browser_and_skips_helpers() {
        let order =
            "dev.s1code.app\ncom.google.Chrome.helper\norg.mozilla.firefox\ncom.apple.Safari";
        assert_eq!(recent(order, MAC_BROWSERS), Some("org.mozilla.firefox"));
        assert_eq!(recent("dev.s1code.app", MAC_BROWSERS), None);
    }
}
