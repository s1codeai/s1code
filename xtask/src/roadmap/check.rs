use std::collections::{BTreeSet, HashSet};

use super::model::{Revision, State, Status, StatusFile};

pub fn seal(revision: &Revision) -> String {
    let mut canonical = revision.clone();
    canonical.seal = None;
    canonical.state = State::Adopted;
    let bytes = serde_json::to_vec(&canonical).unwrap_or_default();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("fnv1a64:{hash:016x}")
}

pub fn structural_diff(parent: &Revision, child: &Revision) -> BTreeSet<String> {
    let mut targets = BTreeSet::new();
    let ids = |revision: &Revision| -> BTreeSet<String> {
        revision.milestones.iter().map(|m| m.id.clone()).collect()
    };
    for id in ids(parent).symmetric_difference(&ids(child)) {
        targets.insert(id.clone());
    }
    for old in &parent.milestones {
        if let Some(new) = child.milestones.iter().find(|m| m.id == old.id)
            && (old.track != new.track || old.weeks != new.weeks || old.depends != new.depends)
        {
            targets.insert(old.id.clone());
        }
    }
    let items = |revision: &Revision| -> BTreeSet<(String, String)> {
        revision
            .items()
            .map(|(milestone, item)| (item.id.clone(), milestone.id.clone()))
            .collect()
    };
    for (item, _) in items(parent).symmetric_difference(&items(child)) {
        targets.insert(item.clone());
    }
    let gates = |revision: &Revision| -> BTreeSet<(String, u32, Vec<String>)> {
        revision
            .gates
            .iter()
            .map(|gate| (gate.id.clone(), gate.week, gate.milestones.clone()))
            .collect()
    };
    for (gate, _, _) in gates(parent).symmetric_difference(&gates(child)) {
        targets.insert(gate.clone());
    }
    targets
}

fn integrity(revision: &Revision, problems: &mut Vec<String>) {
    let at = format!("r{}", revision.revision);
    let mut push = |message: String| problems.push(format!("{at}: {message}"));
    let tracks: HashSet<&str> = revision.tracks.iter().map(|t| t.id.as_str()).collect();
    if tracks.len() != revision.tracks.len() {
        push("track ids must be unique".into());
    }
    let (milestones, items) = milestone_problems(revision, &tracks, &mut push);
    reference_problems(revision, &milestones, &mut push);
    block_problems(revision, &milestones, &items, &mut push);
    next_problems(revision, &items, &mut push);
}

fn milestone_problems<'r>(
    revision: &'r Revision,
    tracks: &HashSet<&str>,
    push: &mut impl FnMut(String),
) -> (HashSet<&'r str>, HashSet<&'r str>) {
    let mut milestones = HashSet::new();
    let mut items = HashSet::new();
    for milestone in &revision.milestones {
        if !milestones.insert(milestone.id.as_str()) {
            push(format!("duplicate milestone `{}`", milestone.id));
        }
        if !tracks.contains(milestone.track.as_str()) {
            push(format!(
                "milestone `{}` uses unknown track `{}`",
                milestone.id, milestone.track
            ));
        }
        match (milestone.track == "later", milestone.weeks) {
            (true, Some(_)) => push(format!(
                "milestone `{}` is on track `later`; drop `weeks`",
                milestone.id
            )),
            (false, None) => push(format!(
                "milestone `{}` needs `weeks = [start, end]`",
                milestone.id
            )),
            (false, Some([start, end]))
                if start == 0 || start > end || end > revision.window_weeks =>
            {
                push(format!(
                    "milestone `{}` weeks must satisfy 1 <= start <= end <= {}",
                    milestone.id, revision.window_weeks
                ))
            }
            _ => {}
        }
        for item in &milestone.items {
            if !items.insert(item.id.as_str()) {
                push(format!("duplicate item `{}`", item.id));
            }
            if !item.id.starts_with(&format!("{}.", milestone.id)) {
                push(format!(
                    "item `{}` must be named `{}.<n>`",
                    item.id, milestone.id
                ));
            }
        }
    }
    (milestones, items)
}

fn reference_problems(
    revision: &Revision,
    milestones: &HashSet<&str>,
    push: &mut impl FnMut(String),
) {
    for milestone in &revision.milestones {
        for dep in &milestone.depends {
            if !milestones.contains(dep.as_str()) {
                push(format!(
                    "milestone `{}` depends on unknown `{dep}`",
                    milestone.id
                ));
            }
        }
    }
    for gate in &revision.gates {
        if gate.week == 0 || gate.week > revision.window_weeks {
            push(format!("gate `{}` week is outside the window", gate.id));
        }
        for id in &gate.milestones {
            if !milestones.contains(id.as_str()) {
                push(format!("gate `{}` names unknown milestone `{id}`", gate.id));
            }
        }
    }
}

fn block_problems(
    revision: &Revision,
    milestones: &HashSet<&str>,
    items: &HashSet<&str>,
    push: &mut impl FnMut(String),
) {
    let mut blocks = HashSet::new();
    let mut claimed = HashSet::new();
    for block in &revision.blocks {
        if !blocks.insert(block.id.as_str()) || milestones.contains(block.id.as_str()) {
            push(format!("block id `{}` must be unique", block.id));
        }
        if block.items.is_empty() {
            push(format!("block `{}` needs at least one item", block.id));
        }
        for id in &block.items {
            if !items.contains(id.as_str()) {
                push(format!("block `{}` names unknown item `{id}`", block.id));
            }
            if !claimed.insert(id.as_str()) {
                push(format!("item `{id}` belongs to more than one block"));
            }
        }
    }
    for block in &revision.blocks {
        for id in &block.after {
            if !blocks.contains(id.as_str()) && !items.contains(id.as_str()) {
                push(format!(
                    "block `{}` waits on unknown block or item `{id}`",
                    block.id
                ));
            }
            if block.items.contains(id) || id == &block.id {
                push(format!("block `{}` cannot wait on itself", block.id));
            }
        }
    }
}

fn next_problems(revision: &Revision, items: &HashSet<&str>, push: &mut impl FnMut(String)) {
    let mut seen = HashSet::new();
    for id in &revision.next {
        if !items.contains(id.as_str()) {
            push(format!("`next` names unknown item `{id}`"));
        }
        if !seen.insert(id) {
            push(format!("`next` lists `{id}` twice"));
        }
    }
}

pub fn check(revisions: &[Revision], status: &StatusFile) -> Vec<String> {
    let mut problems = Vec::new();
    if revisions.is_empty() {
        problems.push("docs/roadmap/revisions has no r1.toml".into());
        return problems;
    }
    for (index, revision) in revisions.iter().enumerate() {
        let number = index as u32 + 1;
        let at = format!("r{number}");
        if revision.revision != number {
            problems.push(format!(
                "{at}: `revision = {}` must match the file name",
                revision.revision
            ));
        }
        integrity(revision, &mut problems);
        let last = index + 1 == revisions.len();
        match (revision.state, &revision.seal) {
            (State::Adopted, Some(stored)) if *stored != seal(revision) => problems.push(format!(
                "{at}: adopted revisions are sealed and must not change; run `cargo xtask roadmap fork \"<title>\"` and edit the new revision instead"
            )),
            (State::Adopted, None) => problems.push(format!(
                "{at}: adopted revision has no seal; run `cargo xtask roadmap adopt`"
            )),
            (State::Draft, Some(_)) => {
                problems.push(format!("{at}: drafts carry no seal; remove `seal`"))
            }
            (State::Draft, None) if !last => problems.push(format!(
                "{at}: only the newest revision may be a draft; adopt it before forking"
            )),
            _ => {}
        }
        if index == 0 {
            if revision.parent.is_some() || !revision.changes.is_empty() {
                problems.push(format!(
                    "{at}: the first revision has no parent and no changes"
                ));
            }
            continue;
        }
        if revision.parent != Some(number - 1) {
            problems.push(format!("{at}: `parent` must be {}", number - 1));
        }
        let parent = &revisions[index - 1];
        let known: HashSet<String> = parent
            .milestones
            .iter()
            .map(|m| m.id.clone())
            .chain(parent.items().map(|(_, item)| item.id.clone()))
            .chain(parent.gates.iter().map(|g| g.id.clone()))
            .chain(revision.milestones.iter().map(|m| m.id.clone()))
            .chain(revision.items().map(|(_, item)| item.id.clone()))
            .chain(revision.gates.iter().map(|g| g.id.clone()))
            .collect();
        let mut explained = HashSet::new();
        for change in &revision.changes {
            if !known.contains(&change.target) {
                problems.push(format!("{at}: change targets unknown `{}`", change.target));
            }
            if change.why.trim().is_empty() {
                problems.push(format!("{at}: change on `{}` needs a `why`", change.target));
            }
            explained.insert(change.target.as_str());
        }
        for target in structural_diff(parent, revision) {
            if !explained.contains(target.as_str()) {
                problems.push(format!(
                    "{at}: `{target}` differs from r{} (added, removed, moved, retimed or re-linked); record it in `[[changes]]` with kind and why",
                    number - 1
                ));
            }
        }
    }
    let latest = &revisions[revisions.len() - 1];
    for (id, entry) in &status.items {
        let at = format!("status.toml `{id}`");
        if latest.item(id).is_none() {
            problems.push(format!(
                "{at}: no such item in r{}; drop the entry or fix the id",
                latest.revision
            ));
        }
        if entry.status == Status::Done && entry.pr.is_none() && entry.commit.is_none() {
            problems.push(format!(
                "{at}: `done` needs evidence; pass `--pr <url>` or `--commit <sha>`"
            ));
        }
        if entry.status == Status::Blocked && entry.note.is_none() {
            problems.push(format!("{at}: `blocked` needs `--note <why>`"));
        }
        if let Some(pr) = &entry.pr
            && !pr.starts_with("https://")
        {
            problems.push(format!("{at}: `pr` must be a full https URL"));
        }
    }
    problems
}
