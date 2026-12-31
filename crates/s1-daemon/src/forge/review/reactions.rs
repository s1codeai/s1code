use super::*;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReactionGroup {
    content: String,
    viewer_has_reacted: bool,
    reactors: Reactors,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reactors {
    total_count: u32,
    nodes: Vec<Option<User>>,
}

#[derive(Deserialize)]
struct User {
    login: String,
}

impl ReactionGroup {
    pub(crate) fn decode(groups: Vec<Self>) -> Result<Vec<ForgeReaction>, Error> {
        groups
            .into_iter()
            .filter(|g| g.reactors.total_count > 0)
            .map(|g| {
                let content =
                    ReactionContent::parse(&g.content.to_ascii_lowercase().replace('_', "-"))
                        .ok_or(Error::Invalid)?;
                Ok(ForgeReaction {
                    content,
                    count: g.reactors.total_count,
                    viewer_has_reacted: g.viewer_has_reacted,
                    actors: g
                        .reactors
                        .nodes
                        .into_iter()
                        .flatten()
                        .map(|u| u.login)
                        .collect(),
                })
            })
            .collect()
    }
}

const SUBJECT: &str = "query ReactionSubject($id:ID!) {
    node(id:$id) {
        ... on IssueComment { issue { id } pullRequest { id } }
        ... on PullRequestReviewComment { reviewCommentParent: pullRequest { id } }
        ... on PullRequestReview { reviewParent: pullRequest { id } }
    }
}";

impl Forge {
    pub(in crate::forge) async fn set_reaction(
        &self,
        repo: &Repository,
        parent: &str,
        is_pull: bool,
        change: SetReaction,
    ) -> Result<(), Error> {
        let id = change.subject_id.as_deref().unwrap_or(parent);
        if id != parent {
            let answer: Value = self
                .review_query(repo, "ReactionSubject", SUBJECT, json!({"id":id}))
                .await?;
            let fields: &[&str] = if is_pull {
                &["pullRequest", "reviewParent", "reviewCommentParent"]
            } else {
                &["issue"]
            };
            if !fields
                .iter()
                .any(|key| answer["node"][key]["id"].as_str() == Some(parent))
            {
                return Err(Error::Invalid);
            }
        }
        let (operation, field) = if change.reacted {
            ("AddReaction", "addReaction")
        } else {
            ("RemoveReaction", "removeReaction")
        };
        let query = format!(
            "mutation {operation}($subject: ID!, $content: ReactionContent!) {{ {field}(input: {{subjectId:$subject,content:$content}}) {{ clientMutationId }} }}"
        );
        let content = change
            .content
            .as_str()
            .replace('-', "_")
            .to_ascii_uppercase();
        self.review_mutation(
            repo,
            operation,
            &query,
            json!({"subject":id,"content":content}),
        )
        .await
    }
}

pub(in crate::forge) fn decode<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<ForgeReaction>, D::Error> {
    ReactionGroup::decode(Vec::deserialize(deserializer)?).map_err(serde::de::Error::custom)
}
