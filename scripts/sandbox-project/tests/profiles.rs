use grove::profiles::PROFILES;

#[test]
fn profiles_have_unique_ids() {
    let mut ids = std::collections::BTreeSet::new();
    assert!(PROFILES.iter().all(|profile| ids.insert(profile.id)));
}
