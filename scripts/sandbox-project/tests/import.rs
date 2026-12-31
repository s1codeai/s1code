use grove::import::read;

#[test]
fn rejection_preserves_physical_line_number() {
    let result = read(&include_bytes!("../fixture/broken.env")[..]).unwrap();
    assert_eq!(result.records.len(), 2);
    assert_eq!(result.diagnostics[0].line, 3);
}
