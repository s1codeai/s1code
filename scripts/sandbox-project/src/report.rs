use crate::import::Import;

pub fn escape(source: &str) -> String {
    source
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn html(result: &Import) -> String {
    let mut diagnostics = String::new();
    for entry in &result.diagnostics {
        diagnostics.push_str(&format!(
            "<article><h2>{}</h2><pre>{}</pre></article>\n",
            entry.label(),
            escape(&entry.source),
        ));
    }
    include_str!("../docs/report.html").replace("{{diagnostics}}", &diagnostics)
}
