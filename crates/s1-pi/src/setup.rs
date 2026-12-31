use std::io;
use std::path::Path;

#[cfg(unix)]
pub const INSTALL: &str = "curl -fsSL https://pi.dev/install.sh | sh";
#[cfg(windows)]
pub const INSTALL: &str = "irm https://pi.dev/install.ps1 | iex";

pub fn sign_in_args(dir: &Path) -> io::Result<[String; 2]> {
    let menu = dir.join("pi-sign-in.mjs");
    std::fs::write(&menu, include_str!("sign-in.mjs"))?;
    Ok(["--extension".into(), menu.to_string_lossy().into_owned()])
}
