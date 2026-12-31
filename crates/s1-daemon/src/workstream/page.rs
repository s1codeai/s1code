use std::fmt::Write;

use serde::Deserialize;
use std::collections::BTreeMap;

type Tokens = BTreeMap<String, String>;

#[derive(Deserialize)]
struct Page {
    policy: Vec<String>,
    fonts: Fonts,
    tokens: Tokens,
    surfaces: Tokens,
    css: String,
    script: String,
}

#[derive(Deserialize)]
struct Fonts {
    sans: String,
    mono: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Theme {
    css_vars: Palettes,
}

#[derive(Deserialize)]
struct Palettes {
    theme: Tokens,
    light: Tokens,
    dark: Tokens,
}

const PAGE: &str = include_str!("../../../../app/render-page.json");
const THEME: &str = include_str!("../../../../app/theme.json");
const DOCTYPE: &str = "<!doctype";

fn colors(page: &Page, palette: &Tokens) -> String {
    let mut css = String::new();
    for (variable, token) in &page.tokens {
        if let Some(color) = palette.get(token) {
            let _ = write!(css, "{variable}:{color};");
        }
    }
    for (variable, token) in &page.surfaces {
        if let Some(color) = palette.get(token) {
            let _ = write!(
                css,
                "{variable}:color-mix(in srgb, {color} 14%, transparent);"
            );
        }
    }
    css
}

fn body(page: &str) -> &str {
    let text = page.trim_start();
    let starts = text
        .get(..DOCTYPE.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(DOCTYPE));
    match text.split_once('>') {
        Some((_, rest)) if starts => rest,
        _ => page,
    }
}

pub(crate) fn standalone(title: &str, html: &str) -> serde_json::Result<String> {
    let page: Page = serde_json::from_str(PAGE)?;
    let Palettes { theme, light, dark } = serde_json::from_str::<Theme>(THEME)?.css_vars;
    let radius = theme.get("radius-box").map_or("0", String::as_str);
    let title = title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    Ok([
        "<!doctype html>\n<html>\n<head>\n".to_owned(),
        format!(
            "<meta http-equiv=\"Content-Security-Policy\" content=\"{}\">\n",
            page.policy.join("; ")
        ),
        "<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n".to_owned(),
        format!("<title>{title}</title>\n<style>\n"),
        format!(
            ":root{{color-scheme:light dark;--radius:{radius};--font-sans:{};--font-mono:{};{}}}\n",
            page.fonts.sans,
            page.fonts.mono,
            colors(&page, &light)
        ),
        format!(
            "@media (prefers-color-scheme:dark){{:root{{{}}}}}\n",
            colors(&page, &dark)
        ),
        format!("{}\nhtml{{padding:24px}}\n</style>\n", page.css),
        format!("<script>{}</script>\n", page.script),
        body(html).to_owned(),
    ]
    .concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_page_carries_every_colour_for_both_appearances() {
        let saved = standalone("Before & after", "<!DOCTYPE html><h1>Sizes</h1>").unwrap();
        let page: Page = serde_json::from_str(PAGE).unwrap();
        for variable in page.tokens.keys().chain(page.surfaces.keys()) {
            assert_eq!(
                saved.matches(&format!("{variable}:")).count(),
                2,
                "{variable}"
            );
        }
        assert_eq!(saved.to_lowercase().matches("<!doctype").count(), 1);
        assert!(saved.contains("<title>Before &amp; after</title>"));
        assert!(saved.ends_with("<h1>Sizes</h1>"));
        let policy = saved.find("default-src 'none'").unwrap();
        assert!(policy < saved.find("<h1>").unwrap());
    }
}
