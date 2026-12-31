use std::path::Path;

use serde_json::Value;

use super::Text;

pub(super) fn cells(path: &Path, text: &mut Text) -> Option<()> {
    let notebook: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    for (index, cell) in notebook["cells"].as_array()?.iter().enumerate() {
        let kind = cell["cell_type"].as_str().unwrap_or("raw");
        text.heading(&format!("Cell {} ({kind})", index + 1));
        text.push(&lines(&cell["source"]));
        text.push("\n");
        for output in cell["outputs"].as_array().into_iter().flatten() {
            let shown = match output["output_type"].as_str() {
                Some("stream") => lines(&output["text"]),
                Some("error") => format!(
                    "{}: {}",
                    output["ename"].as_str().unwrap_or("Error"),
                    output["evalue"].as_str().unwrap_or_default()
                ),
                Some(_) | None => lines(&output["data"]["text/plain"]),
            };
            if !shown.trim().is_empty() {
                text.push("Output:\n");
                text.push(&shown);
                text.push("\n");
            }
        }
    }
    Some(())
}

fn lines(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(lines) => lines.iter().filter_map(Value::as_str).collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => String::new(),
    }
}
