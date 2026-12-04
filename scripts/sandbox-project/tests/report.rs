use grove::{import, report};

#[test]
fn report_escapes_source_text() {
    let result = import::read(&include_bytes!("../fixture/html.env")[..]).unwrap();
    assert!(report::html(&result).contains("&lt;missing&gt;&amp;"));
}
