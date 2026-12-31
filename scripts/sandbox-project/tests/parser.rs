use grove::parser::parse;

#[test]
fn padded_fields_are_trimmed() {
    let entry = parse("  species = maple  ").unwrap();
    assert_eq!((entry.key, entry.value), ("species", "maple"));
}

#[test]
fn empty_value_is_present() {
    assert_eq!(parse("species=").unwrap().value, "");
}
