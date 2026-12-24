use s1_protocol::remote::{Grants, Scope};

pub struct Choices {
    pub available: Vec<Scope>,
    pub standard: Vec<Scope>,
    pub read_only: Vec<Scope>,
    pub limited: bool,
}

pub fn choices(held: &[Scope]) -> Choices {
    let available: Vec<_> = held
        .iter()
        .copied()
        .filter(|scope| {
            held.contains(&Scope::Read)
                && (*scope != Scope::TerminalOperate || held.contains(&Scope::TerminalRead))
        })
        .collect();
    let granted = Grants::from_scopes(&available);
    let preset = |options: &Grants| {
        granted
            .intersect(options)
            .map_or_else(Vec::new, |scopes| scopes.scopes().to_vec())
    };
    let standard = preset(&Grants::standard());
    Choices {
        available,
        limited: standard != Grants::standard().scopes(),
        standard,
        read_only: preset(&Grants::read_only()),
    }
}

pub fn toggle(held: &[Scope], selected: &[Scope], scope: Scope, on: bool) -> Vec<Scope> {
    let allowed = choices(held).available;
    let changes = allowed.contains(&scope);
    allowed
        .into_iter()
        .filter(|item| {
            if *item == Scope::Read {
                return true;
            }
            if changes {
                if *item == scope {
                    return on;
                }
                if scope == Scope::TerminalOperate && *item == Scope::TerminalRead && on {
                    return true;
                }
                if scope == Scope::TerminalRead && *item == Scope::TerminalOperate && !on {
                    return false;
                }
            }
            selected.contains(item)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preset_only_offers_scopes_the_issuer_can_delegate() {
        let full = Grants::standard();
        let all = choices(full.scopes());
        assert!(!all.limited);
        assert_eq!(all.standard, full.scopes());
        assert_eq!(all.read_only, Grants::read_only().scopes());
        assert!(!all.available.contains(&Scope::RelayConfigure));
        let held = [
            Scope::Read,
            Scope::Settings,
            Scope::AccessRead,
            Scope::AccessWrite,
        ];
        let limited = choices(&held);
        assert!(limited.limited);
        assert_eq!(limited.standard, held);
        assert_eq!(limited.read_only, [Scope::Read]);
        assert_eq!(
            toggle(&held, &limited.read_only, Scope::Providers, true),
            [Scope::Read]
        );
        assert_eq!(
            toggle(&held, &limited.read_only, Scope::Read, false),
            [Scope::Read]
        );
        assert!(choices(&[Scope::Settings]).available.is_empty());
        assert!(
            !choices(Scope::ALL)
                .standard
                .contains(&Scope::RelayConfigure)
        );
    }

    #[test]
    fn a_terminal_can_only_be_controlled_when_its_output_is_visible() {
        let held = [Scope::Read, Scope::TerminalRead, Scope::TerminalOperate];
        let control = toggle(&held, &[Scope::Read], Scope::TerminalOperate, true);
        assert_eq!(control, held);
        assert_eq!(
            toggle(&held, &control, Scope::TerminalRead, false),
            [Scope::Read]
        );
        assert_eq!(
            toggle(&held, &control, Scope::TerminalOperate, false),
            held[..2]
        );
        let partial = choices(&[Scope::Read, Scope::TerminalOperate]);
        assert_eq!(partial.available, [Scope::Read]);
        assert_eq!(partial.standard, [Scope::Read]);
    }
}
