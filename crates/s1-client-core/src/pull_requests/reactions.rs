use s1_protocol::review::{ForgeReaction, SetReaction};

pub fn preview_reactions(
    mut reactions: Vec<ForgeReaction>,
    change: &SetReaction,
    viewer: Option<&str>,
) -> Vec<ForgeReaction> {
    let found = reactions
        .iter()
        .position(|item| item.content == change.content);
    match found {
        Some(index) => {
            let item = &mut reactions[index];
            if item.viewer_has_reacted == change.reacted {
                return reactions;
            }
            item.viewer_has_reacted = change.reacted;
            if change.reacted {
                item.count = item.count.saturating_add(1);
                item.actors.extend(viewer.map(str::to_owned));
            } else {
                item.count = item.count.saturating_sub(1);
                if let Some(viewer) = viewer {
                    item.actors
                        .retain(|actor| !actor.eq_ignore_ascii_case(viewer));
                }
                if item.count == 0 {
                    reactions.remove(index);
                }
            }
        }
        None => {
            if change.reacted {
                reactions.push(ForgeReaction {
                    content: change.content,
                    count: 1,
                    viewer_has_reacted: true,
                    actors: viewer.map(str::to_owned).into_iter().collect(),
                });
            }
        }
    }
    reactions
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::review::ReactionContent;

    #[test]
    fn optimistic_reactions_are_idempotent_and_remove_empty_counts() {
        let mut change = SetReaction {
            subject_id: None,
            content: ReactionContent::ThumbsUp,
            reacted: true,
        };
        let first = preview_reactions(Vec::new(), &change, Some("viewer"));
        assert_eq!(first[0].count, 1);
        assert_eq!(
            preview_reactions(first.clone(), &change, Some("viewer")),
            first
        );
        change.reacted = false;
        assert!(preview_reactions(first, &change, Some("viewer")).is_empty());
    }
}
