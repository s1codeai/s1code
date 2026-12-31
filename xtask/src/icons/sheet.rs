use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};
use serde_json::{Map, Value};

use super::svg::{self, Grid};
use super::{Set, file_problems, page};

const OUT: &str = "target/icons";
const COLUMNS: usize = 6;
const ROWS: usize = 4;
const CELL_W: f32 = 176.0;
const CELL_H: f32 = 266.0;
const PAD: f32 = 16.0;
const BOARD: f32 = 128.0;
const DEVICE_SCALE: f32 = 2.0;
const FONT: &str = "PingFang SC, Helvetica Neue, Helvetica, Arial, sans-serif";
const INK: (&str, f32) = ("#1c1c1e", 1.0);

struct Cell {
    label: String,
    meaning: String,
    grid: Grid,
    source: String,
    problems: usize,
}

struct Paint<'a> {
    color: (String, f32),
    tokens: &'a Map<String, Value>,
}

pub fn color(value: &str) -> (String, f32) {
    let value = value.trim();
    if value.starts_with('#') && value.len() == 7 {
        return (value.to_owned(), 1.0);
    }
    let inside = value
        .strip_prefix("rgb(")
        .and_then(|rest| rest.strip_suffix(')'))
        .unwrap_or("0 0 0");
    let (channels, alpha) = inside.split_once('/').unwrap_or((inside, "1"));
    let rgb: Vec<u8> = channels
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u8>().ok())
        .collect();
    let [r, g, b] = rgb[..] else {
        return ("#000000".to_owned(), 1.0);
    };
    (
        format!("#{r:02x}{g:02x}{b:02x}"),
        alpha.trim().parse().unwrap_or(1.0),
    )
}

fn token(tokens: &Map<String, Value>, name: &str) -> (String, f32) {
    color(
        tokens
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or("#000000"),
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn glyph(out: &mut String, cell: &Cell, x: f32, y: f32, size: f32, paint: (String, f32)) {
    let scale = size / cell.grid.size() as f32;
    let body = svg::inner(&cell.source).replace("\"black\"", &format!("\"{}\"", paint.0));
    let _ = write!(
        out,
        "<g transform=\"translate({x} {y}) scale({scale})\" opacity=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{body}</g>",
        paint.1,
        paint.0,
        svg::STROKE
    );
}

fn text(
    out: &mut String,
    x: f32,
    y: f32,
    size: f32,
    weight: u32,
    paint: &(String, f32),
    value: &str,
) {
    let _ = write!(
        out,
        "<text x=\"{x}\" y=\"{y}\" font-family=\"{FONT}\" font-size=\"{size}\" font-weight=\"{weight}\" fill=\"{}\" fill-opacity=\"{}\">{}</text>",
        paint.0,
        paint.1,
        escape(value)
    );
}

fn board(out: &mut String, cell: &Cell, x: f32, y: f32) {
    let grid = cell.grid.size();
    let unit = BOARD / grid as f32;
    let _ = write!(
        out,
        "<rect x=\"{x}\" y=\"{y}\" width=\"{BOARD}\" height=\"{BOARD}\" rx=\"6\" fill=\"#ffffff\" stroke=\"#1c1c1e\" stroke-opacity=\"0.1\"/>"
    );
    for i in 0..=grid {
        let offset = i as f32 * unit;
        let _ = write!(
            out,
            "<path d=\"M{} {y}V{}M{x} {}H{}\" stroke=\"#2f6fe4\" stroke-opacity=\"0.22\" stroke-width=\"0.5\"/>",
            x + offset,
            y + BOARD,
            y + offset,
            x + BOARD
        );
    }
    let _ = write!(
        out,
        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"#dc3c3d\" stroke-opacity=\"0.55\" stroke-width=\"0.75\" stroke-dasharray=\"3 2\"/>",
        x + unit,
        y + unit,
        BOARD - 2.0 * unit,
        BOARD - 2.0 * unit
    );
    glyph(out, cell, x, y, BOARD, (INK.0.to_owned(), INK.1));
}

fn strip(out: &mut String, cell: &Cell, x: f32, y: f32, paint: Paint) {
    let background = token(paint.tokens, "background");
    let hover = token(paint.tokens, "surface-2");
    let label = token(paint.tokens, "fg-2");
    let _ = write!(
        out,
        "<rect x=\"{x}\" y=\"{y}\" width=\"160\" height=\"36\" rx=\"8\" fill=\"{}\" stroke=\"#1c1c1e\" stroke-opacity=\"0.08\"/>",
        background.0
    );
    match cell.grid {
        Grid::Standard => {
            let _ = write!(
                out,
                "<rect x=\"{}\" y=\"{}\" width=\"28\" height=\"28\" rx=\"8\" fill=\"{}\" fill-opacity=\"{}\"/><rect x=\"{}\" y=\"{}\" width=\"24\" height=\"24\" rx=\"8\" fill=\"{}\" fill-opacity=\"{}\"/>",
                x + 4.0,
                y + 4.0,
                hover.0,
                hover.1,
                x + 38.0,
                y + 6.0,
                hover.0,
                hover.1
            );
            glyph(out, cell, x + 10.0, y + 10.0, 16.0, paint.color.clone());
            glyph(out, cell, x + 43.0, y + 11.0, 14.0, paint.color.clone());
            glyph(out, cell, x + 72.0, y + 10.0, 16.0, paint.color.clone());
            text(out, x + 94.0, y + 23.0, 13.0, 400, &label, "Text");
        }
        Grid::Micro => {
            text(out, x + 10.0, y + 22.5, 12.0, 400, &label, "Text");
            glyph(out, cell, x + 38.0, y + 12.0, 12.0, paint.color.clone());
            text(out, x + 66.0, y + 23.0, 13.0, 400, &label, "Text");
            glyph(out, cell, x + 96.0, y + 12.0, 12.0, paint.color.clone());
        }
    }
}

fn page_svg(cells: &[Cell], light: &Map<String, Value>, dark: &Map<String, Value>) -> String {
    let rows = cells.len().div_ceil(COLUMNS);
    let width = PAD * 2.0 + COLUMNS as f32 * CELL_W;
    let height = PAD * 2.0 + rows as f32 * CELL_H;
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\"><rect width=\"{width}\" height=\"{height}\" fill=\"#f4f4f3\"/>"
    );
    let ink = (INK.0.to_owned(), INK.1);
    let muted = (INK.0.to_owned(), 0.55);
    let warn = ("#dc3c3d".to_owned(), 1.0);
    for (index, cell) in cells.iter().enumerate() {
        let x = PAD + (index % COLUMNS) as f32 * CELL_W;
        let y = PAD + (index / COLUMNS) as f32 * CELL_H;
        let _ = write!(
            out,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"10\" fill=\"#ffffff\" stroke=\"#1c1c1e\" stroke-opacity=\"0.1\"/>",
            x + 4.0,
            y + 4.0,
            CELL_W - 8.0,
            CELL_H - 8.0
        );
        text(&mut out, x + 14.0, y + 24.0, 12.0, 600, &ink, &cell.label);
        text(
            &mut out,
            x + 14.0,
            y + 40.0,
            11.0,
            400,
            &muted,
            &cell.meaning,
        );
        if cell.problems > 0 {
            text(
                &mut out,
                x + CELL_W - 52.0,
                y + 24.0,
                11.0,
                600,
                &warn,
                &format!("lint {}", cell.problems),
            );
        }
        board(&mut out, cell, x + 24.0, y + 50.0);
        strip(
            &mut out,
            cell,
            x + 8.0,
            y + 184.0,
            Paint {
                color: token(light, "fg-3"),
                tokens: light,
            },
        );
        strip(
            &mut out,
            cell,
            x + 8.0,
            y + 222.0,
            Paint {
                color: token(dark, "fg-3"),
                tokens: dark,
            },
        );
    }
    out.push_str("</svg>");
    out
}

fn grid_of(source: &str) -> Grid {
    if source.contains("viewBox=\"0 0 12 12\"") {
        Grid::Micro
    } else {
        Grid::Standard
    }
}

fn cell(set: &Set, label: String, name: &str, grid: Grid, source: String) -> Cell {
    let meaning = set
        .entries
        .iter()
        .find(|entry| entry.name == name)
        .map_or_else(
            || "not registered".to_owned(),
            |entry| entry.meaning.clone(),
        );
    let problems = file_problems(name, grid, &source);
    for problem in &problems {
        eprintln!("{problem}");
    }
    Cell {
        label,
        meaning,
        grid,
        source,
        problems: problems.len(),
    }
}

fn named(set: &Set, name: &str, cells: &mut Vec<Cell>) {
    if let Some(source) = set.source(Grid::Standard, name) {
        cells.push(cell(
            set,
            name.to_owned(),
            name,
            Grid::Standard,
            source.to_owned(),
        ));
    }
    if let Some(source) = set.source(Grid::Micro, name) {
        cells.push(cell(
            set,
            format!("micro/{name}"),
            name,
            Grid::Micro,
            source.to_owned(),
        ));
    }
}

fn collect(root: &Path, set: &Set, args: &[String]) -> Result<Vec<Cell>> {
    let mut cells = Vec::new();
    if args.is_empty() {
        for entry in &set.entries {
            named(set, &entry.name, &mut cells);
        }
        for (grid, name) in set.files.keys() {
            if *grid == Grid::Standard && !set.entries.iter().any(|entry| &entry.name == name) {
                named(set, name, &mut cells);
            }
        }
        return Ok(cells);
    }
    for arg in args {
        if arg.ends_with(".svg") {
            let path = if Path::new(arg).is_absolute() {
                PathBuf::from(arg)
            } else {
                root.join(arg)
            };
            let source =
                fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            let name = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("draft")
                .to_owned();
            let grid = grid_of(&source);
            cells.push(cell(set, name.clone(), &name, grid, source));
            continue;
        }
        let before = cells.len();
        named(set, arg, &mut cells);
        if cells.len() == before {
            bail!(
                "no icon named `{arg}` in {}; pass a registered name or a path to an .svg file",
                super::DIR
            );
        }
    }
    Ok(cells)
}

fn rasterize(svg: &str, fonts: &Options) -> Result<Pixmap> {
    let tree = Tree::from_str(svg, fonts).context("building the sheet")?;
    let size = tree.size();
    let mut pixmap = Pixmap::new(
        (size.width() * DEVICE_SCALE).ceil() as u32,
        (size.height() * DEVICE_SCALE).ceil() as u32,
    )
    .context("allocating the sheet")?;
    resvg::render(
        &tree,
        Transform::from_scale(DEVICE_SCALE, DEVICE_SCALE),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

pub fn run(root: &Path, args: Vec<String>) -> Result<bool> {
    let set = Set::load(root)?;
    let cells = collect(root, &set, &args)?;
    let [light, dark] = page::theme(root)?;
    let dir = root.join(OUT);
    fs::create_dir_all(&dir)?;
    for stale in fs::read_dir(&dir)? {
        let path = stale?.path();
        if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("sheet-") && name.ends_with(".png"))
        {
            fs::remove_file(path)?;
        }
    }
    let mut fonts = Options::default();
    fonts.fontdb_mut().load_system_fonts();
    let clean = cells.iter().all(|cell| cell.problems == 0);
    for (index, chunk) in cells.chunks(COLUMNS * ROWS).enumerate() {
        let pixmap = rasterize(&page_svg(chunk, &light, &dark), &fonts)?;
        let path = dir.join(format!("sheet-{}.png", index + 1));
        pixmap
            .save_png(&path)
            .with_context(|| format!("writing {}", path.display()))?;
        let names: Vec<&str> = chunk.iter().map(|cell| cell.label.as_str()).collect();
        println!("{}  ({})", path.display(), names.join(", "));
    }
    println!(
        "icons sheet: {} masters at {DEVICE_SCALE}x; each cell shows the master on its pixel grid with the 1 px safe margin, then the icon at real size on the light and dark app background",
        cells.len()
    );
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::color;

    #[test]
    fn parses_theme_colors() {
        assert_eq!(color("#fafafa"), ("#fafafa".to_owned(), 1.0));
        assert_eq!(color("rgb(28 28 30 / 0.62)"), ("#1c1c1e".to_owned(), 0.62));
        assert_eq!(color("rgb(238 238 240)"), ("#eeeef0".to_owned(), 1.0));
    }
}
