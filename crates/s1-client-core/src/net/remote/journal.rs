use std::fmt::Arguments;

#[cfg(not(target_arch = "wasm32"))]
const LIMIT: u64 = 512 * 1024;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn note(environment: &str, event: Arguments<'_>) {
    use std::io::Write;

    let Some(home) = super::super::application_home() else {
        return;
    };
    let line = format!("{} {environment} {event}\n", super::now());
    let write = move || {
        let directory = home.join("logs");
        std::fs::create_dir_all(&directory)?;
        let path = directory.join("connections.log");
        if std::fs::metadata(&path).is_ok_and(|file| file.len() >= LIMIT) {
            std::fs::rename(&path, directory.join("connections.previous.log"))?;
        }
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?
            .write_all(line.as_bytes())
    };
    match tokio::runtime::Handle::try_current() {
        Ok(runtime) => drop(runtime.spawn_blocking(write)),
        Err(_) => drop(write()),
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn note(_environment: &str, _event: Arguments<'_>) {}
