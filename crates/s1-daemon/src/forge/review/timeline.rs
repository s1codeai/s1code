use super::*;
use crate::forge::issues::Connection;
use serde::Deserialize;

const QUERY:&str=reaction_document!("query IssueTimeline($owner:String!,$name:String!,$number:Int!){
 viewer { login avatarUrl }
 repository(owner:$owner,name:$name) {
   viewerPermission
   issue(number:$number) {
     viewerCanUpdate locked
     ...ReviewReactions
     timelineItems(last:100,itemTypes:[CLOSED_EVENT REOPENED_EVENT LABELED_EVENT UNLABELED_EVENT ASSIGNED_EVENT UNASSIGNED_EVENT RENAMED_TITLE_EVENT CROSS_REFERENCED_EVENT]){
       nodes { __typename
         ... on ClosedEvent { id createdAt actor{login avatarUrl} }
         ... on ReopenedEvent { id createdAt actor{login avatarUrl} }
         ... on LabeledEvent { id createdAt actor{login avatarUrl} label{name} }
         ... on UnlabeledEvent { id createdAt actor{login avatarUrl} label{name} }
         ... on AssignedEvent { id createdAt actor{login avatarUrl} assignee{ ... on User{login} ... on Bot{login} } }
         ... on UnassignedEvent { id createdAt actor{login avatarUrl} assignee{ ... on User{login} ... on Bot{login} } }
         ... on RenamedTitleEvent { id createdAt actor{login avatarUrl} currentTitle }
         ... on CrossReferencedEvent { id createdAt actor{login avatarUrl} source { ... on PullRequest {title url} ... on Issue {title url} } }
       }
     }
   }
 }
}");

#[derive(Deserialize)]
struct Answer {
    viewer: Option<Actor>,
    repository: Option<TimelineRepo>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TimelineRepo {
    viewer_permission: Option<String>,
    issue: Option<Timeline>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Timeline {
    viewer_can_update: bool,
    locked: bool,
    #[serde(default, deserialize_with = "super::reactions::decode")]
    reaction_groups: Vec<ForgeReaction>,
    timeline_items: Connection<Event>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Actor {
    login: String,
    avatar_url: Option<String>,
}

impl Actor {
    fn avatar(&self) -> Option<(String, String)> {
        Some((self.login.clone(), self.avatar_url.clone()?))
    }
}
#[derive(Deserialize)]
struct Label {
    name: String,
}
#[derive(Deserialize)]
struct Source {
    title: String,
    url: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    #[serde(rename = "__typename")]
    kind: String,
    id: String,
    created_at: String,
    actor: Option<Actor>,
    label: Option<Label>,
    assignee: Option<Actor>,
    current_title: Option<String>,
    source: Option<Source>,
}

impl Event {
    fn decode(self) -> Result<IssueEvent, Error> {
        let kind = match self.kind.as_str() {
            "ClosedEvent" => IssueEventKind::Closed,
            "ReopenedEvent" => IssueEventKind::Reopened,
            "LabeledEvent" => IssueEventKind::Labeled,
            "UnlabeledEvent" => IssueEventKind::Unlabeled,
            "AssignedEvent" => IssueEventKind::Assigned,
            "UnassignedEvent" => IssueEventKind::Unassigned,
            "RenamedTitleEvent" => IssueEventKind::Renamed,
            "CrossReferencedEvent" => IssueEventKind::Referenced,
            _ => return Err(Error::Invalid),
        };
        let detail = self
            .current_title
            .or_else(|| self.label.map(|l| l.name))
            .or_else(|| self.assignee.map(|a| a.login))
            .or_else(|| self.source.as_ref().map(|s| s.title.clone()));
        Ok(IssueEvent {
            id: self.id,
            kind,
            created_at: self.created_at,
            actor: self.actor.map(|a| a.login),
            detail,
            url: self.source.map(|s| s.url),
        })
    }
}

impl Engine {
    pub(crate) async fn issue_timeline(
        &self,
        target: ForgeListTarget,
    ) -> Result<IssueTimeline, RpcError> {
        let repo = self.forge_list_repository(&target).await?;
        let answer: Answer = self
            .forge()
            .review_query(&repo, "IssueTimeline", QUERY, variables(&repo, &target))
            .await
            .map_err(failure)?;
        let data = answer.repository.ok_or(ErrorCode::NotFound)?;
        let issue = data.issue.ok_or(ErrorCode::NotFound)?;
        let triage = matches!(
            data.viewer_permission.as_deref(),
            Some("ADMIN" | "MAINTAIN" | "WRITE" | "TRIAGE")
        );
        let items: Vec<_> = issue.timeline_items.nodes().collect();
        let avatars = answer
            .viewer
            .iter()
            .chain(items.iter().filter_map(|event| event.actor.as_ref()))
            .filter_map(Actor::avatar)
            .collect();
        let events = items
            .into_iter()
            .map(Event::decode)
            .collect::<Result<_, _>>()
            .map_err(failure)?;
        Ok(IssueTimeline {
            events,
            reactions: issue.reaction_groups,
            viewer: answer.viewer.map(|a| a.login),
            can_edit: issue.viewer_can_update,
            can_label: triage,
            can_assign: triage,
            can_comment: !issue.locked || triage,
            avatars,
        })
    }
}
