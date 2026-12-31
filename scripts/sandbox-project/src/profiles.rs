#[derive(Debug, Clone, Copy)]
pub struct Profile {
    pub id: &'static str,
    pub label: &'static str,
    pub separator: char,
}

pub const PROFILES: &[Profile] = &[
    Profile {
        id: "nursery",
        label: "Nursery inventory",
        separator: '=',
    },
    Profile {
        id: "field",
        label: "Field survey",
        separator: '=',
    },
    Profile {
        id: "greenhouse",
        label: "Greenhouse log",
        separator: '=',
    },
];
