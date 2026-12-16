use std::io::Write as _;

use super::*;

fn packed(dir: &Path, name: &str, parts: &[(&str, &str)]) -> Option<String> {
    let path = dir.join(name);
    let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
    for (part, body) in parts {
        zip.start_file(*part, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    extract(&path)
}

fn plain(dir: &Path, name: &str, body: &[u8]) -> Option<String> {
    let path = dir.join(name);
    std::fs::write(&path, body).unwrap();
    extract(&path)
}

const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn relations(of: &[(&str, &str, &str)]) -> String {
    let rows: String = of
        .iter()
        .map(|(id, kind, target)| {
            format!(r#"<Relationship Id="{id}" Type="{R}/{kind}" Target="{target}"/>"#)
        })
        .collect();
    format!("<Relationships>{rows}</Relationships>")
}

#[test]
fn word_documents_keep_paragraphs_tables_and_notes_but_not_deletions() {
    let dir = tempfile::tempdir().unwrap();
    let body = r#"<w:document xmlns:w="w"><w:body>
        <w:p><w:pPr><w:tabs><w:tab/></w:tabs></w:pPr><w:r><w:t>Hello </w:t></w:r><w:r><w:t>世界</w:t></w:r></w:p>
        <w:p><w:del><w:r><w:t>gone</w:t></w:r></w:del><w:r><w:t>a</w:t><w:tab/><w:t>b</w:t></w:r></w:p>
        <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Name</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Age</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
    </w:body></w:document>"#;
    let notes = r#"<w:footnotes xmlns:w="w"><w:footnote><w:p><w:r><w:t>See page 2</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
    let text = packed(
        dir.path(),
        "a.docx",
        &[
            ("word/document.xml", body),
            (
                "word/_rels/document.xml.rels",
                &relations(&[("r1", "footnotes", "footnotes.xml")]),
            ),
            ("word/footnotes.xml", notes),
        ],
    );
    assert_eq!(
        text.as_deref(),
        Some("Hello 世界\na\tb\nName\tAge\n\n## Footnotes\nSee page 2\n")
    );
}

#[test]
fn slides_follow_the_deck_order_and_carry_their_notes() {
    let dir = tempfile::tempdir().unwrap();
    let deck = format!(
        r#"<p:presentation xmlns:p="p" xmlns:r="{R}"><p:sldIdLst><p:sldId id="256" r:id="r2"/><p:sldId id="257" r:id="r1"/></p:sldIdLst></p:presentation>"#
    );
    let slide = |text: &str| {
        format!(r#"<p:sld xmlns:p="p" xmlns:a="a"><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:sld>"#)
    };
    let text = packed(
        dir.path(),
        "a.pptx",
        &[
            ("ppt/presentation.xml", &deck),
            (
                "ppt/_rels/presentation.xml.rels",
                &relations(&[
                    ("r1", "slide", "slides/slide1.xml"),
                    ("r2", "slide", "/ppt/slides/slide2.xml"),
                ]),
            ),
            ("ppt/slides/slide1.xml", &slide("Last")),
            ("ppt/slides/slide2.xml", &slide("First")),
            (
                "ppt/slides/_rels/slide2.xml.rels",
                &relations(&[("n", "notesSlide", "../notesSlides/n.xml")]),
            ),
            ("ppt/notesSlides/n.xml", &slide("Say hi")),
        ],
    );
    assert_eq!(
        text.as_deref(),
        Some("## Slide 1\nFirst\n\nNotes:\nSay hi\n\n## Slide 2\nLast\n")
    );
}

#[test]
fn workbooks_become_tab_separated_rows_with_readable_dates() {
    let dir = tempfile::tempdir().unwrap();
    let book = format!(
        r#"<workbook xmlns:r="{R}"><sheets><sheet name="Sales" sheetId="1" r:id="s1"/></sheets></workbook>"#
    );
    let sheet = r#"<worksheet><sheetData>
        <row><c r="A1" t="s"><v>0</v></c><c r="C1" t="inlineStr"><is><t>When</t></is></c></row>
        <row><c r="A2"><v>3.5</v></c><c r="B2" t="b"><v>1</v></c><c r="C2" s="1"><v>45292</v></c><c r="D2" s="2"><v>45292.5</v></c></row>
        <row><c r="A3"/></row>
    </sheetData></worksheet>"#;
    let styles = r#"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="yyyy&quot;x&quot;"/></numFmts><cellXfs><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="164"/></cellXfs></styleSheet>"#;
    let text = packed(
        dir.path(),
        "a.xlsx",
        &[
            ("xl/workbook.xml", &book),
            (
                "xl/_rels/workbook.xml.rels",
                &relations(&[
                    ("s1", "worksheet", "worksheets/sheet1.xml"),
                    ("t", "sharedStrings", "sharedStrings.xml"),
                    ("y", "styles", "styles.xml"),
                ]),
            ),
            (
                "xl/sharedStrings.xml",
                "<sst><si><r><t>Am</t></r><r><t>ount</t></r></si></sst>",
            ),
            ("xl/styles.xml", styles),
            ("xl/worksheets/sheet1.xml", sheet),
        ],
    );
    assert_eq!(
        text.as_deref(),
        Some("## Sheet: Sales\nAmount\t\tWhen\n3.5\tTRUE\t2024-01-01\t2024-01-01 12:00:00\n")
    );
    assert!(!is_text_date("0.00") && !is_text_date("\"day\" 0") && is_text_date("[h]:00"));
}

fn is_text_date(code: &str) -> bool {
    sheet::is_date_format(code)
}

#[test]
fn open_documents_books_and_notebooks_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let ods = r#"<o:document xmlns:o="o" xmlns:t="t" xmlns:table="table"><table:table table:name="S1"><table:table-row><table:table-cell table:number-columns-repeated="2"><t:p>x</t:p></table:table-cell><table:table-cell/></table:table-row></table:table></o:document>"#;
    assert_eq!(
        packed(dir.path(), "a.ods", &[("content.xml", ods)]).as_deref(),
        Some("## Sheet: S1\nx\tx\n")
    );
    let odt = r#"<o:document xmlns:o="o" xmlns:t="t"><t:h>Title</t:h><t:p>a<t:s t:c="2"/><t:span>b</t:span></t:p></o:document>"#;
    assert_eq!(
        packed(dir.path(), "a.odt", &[("content.xml", odt)]).as_deref(),
        Some("Title\na  b\n")
    );
    let epub = packed(
        dir.path(),
        "a.epub",
        &[
            (
                "META-INF/container.xml",
                r#"<container><rootfile full-path="OEBPS/book.opf"/></container>"#,
            ),
            (
                "OEBPS/book.opf",
                r#"<package><manifest><item id="c" href="ch%201.xhtml"/></manifest><spine><itemref idref="c"/></spine></package>"#,
            ),
            (
                "OEBPS/ch 1.xhtml",
                "<html><head><title>no</title></head><body><h1>One</h1>\n<p>Tom &amp; <b>Jerry</b>&#8212;&nbsp;end</p></body></html>",
            ),
        ],
    );
    assert_eq!(epub.as_deref(), Some("One\n\nTom & Jerry— end\n"));
    let notebook = br##"{"cells":[{"cell_type":"markdown","source":["# Hi\n","there"]},{"cell_type":"code","source":"1+1","outputs":[{"output_type":"execute_result","data":{"text/plain":["2"],"image/png":"AAAA"}}]}]}"##;
    assert_eq!(
        plain(dir.path(), "a.ipynb", notebook).as_deref(),
        Some("## Cell 1 (markdown)\n# Hi\nthere\n\n## Cell 2 (code)\n1+1\nOutput:\n2\n")
    );
}

#[test]
fn rich_text_decodes_its_code_page_and_unicode_escapes() {
    let dir = tempfile::tempdir().unwrap();
    let source = br"{\rtf1\ansi\ansicpg936{\fonttbl{\f0 Arial;}}{\*\generator Word;}\'c4\'e3\'ba\'c3 \b bold\b0\par \u19990?\u30028?\{x\}\u-10179?\u-8704?}";
    assert_eq!(
        plain(dir.path(), "a.rtf", source).as_deref(),
        Some("你好 bold\n世界{x}😀\n")
    );
}

#[test]
fn broken_hostile_and_other_files_yield_nothing() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(plain(dir.path(), "a.docx", b"not a zip"), None);
    assert_eq!(plain(dir.path(), "a.txt", b"plain text"), None);
    assert_eq!(plain(dir.path(), "b.rtf", b"}}}}"), None);
    let deep = format!("{}{}", "<a>".repeat(100_000), "</a>".repeat(100_000));
    assert_eq!(
        packed(dir.path(), "deep.docx", &[("word/document.xml", &deep)]),
        None
    );
}

#[test]
fn long_documents_say_that_they_were_cut() {
    let dir = tempfile::tempdir().unwrap();
    let cell = "x".repeat(MAX_CHARS + 10);
    let notebook = serde_json::json!({"cells": [{"cell_type": "raw", "source": cell}]});
    let text = plain(dir.path(), "a.ipynb", notebook.to_string().as_bytes()).unwrap();
    assert!(text.ends_with(TRUNCATED));
    assert_eq!(text.chars().count(), MAX_CHARS + TRUNCATED.chars().count());
}
