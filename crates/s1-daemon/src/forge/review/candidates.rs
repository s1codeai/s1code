use std::collections::BTreeMap;

use super::*;
use crate::forge::issues::Connection;
use crate::forge::pull_requests::review::Requested;
use serde::Deserialize;

pub(crate) enum Candidates {
    Reviewers,
    Labels,
    Issue,
}

const QUERY:&str="query ForgeCandidates($owner:String!,$name:String!,$number:Int!,$query:String,$people:Boolean!,$labels:Boolean!,$pull:Boolean!){
 repository(owner:$owner,name:$name) {
   labels(first:100) @include(if:$labels) {nodes{name color description} pageInfo {hasNextPage}}
   assignableUsers(first:100,query:$query) @include(if:$people) {nodes{login name} pageInfo {hasNextPage}}
   pullRequest(number:$number) @include(if:$pull) {
      author {login}
      labels(first:100) @include(if:$labels) {nodes{name color description}}
      reviewRequests(first:100) @include(if:$people) {nodes{requestedReviewer {... on User {login} ... on Bot {login} ... on Team {combinedSlug}}}}
   }
 }
}";
#[derive(Deserialize)]
struct Answer {
    repository: Option<Catalog>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    labels: Option<Connection<Label>>,
    assignable_users: Option<Connection<Person>>,
    pull_request: Option<Pull>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pull {
    author: Option<Person>,
    labels: Option<Connection<Label>>,
    review_requests: Option<Connection<Requested>>,
}
#[derive(Deserialize)]
struct Person {
    login: String,
    name: Option<String>,
}
#[derive(Deserialize)]
struct Label {
    name: String,
    description: Option<String>,
    color: Option<String>,
}

impl Engine {
    pub(crate) async fn review_candidates(
        &self,
        input: CandidatesInput,
        kind: Candidates,
    ) -> Result<ForgeCandidates, RpcError> {
        let repo = self.forge_list_repository(&input.target).await?;
        let query = input
            .query
            .as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty());
        if query.is_some_and(|q| q.chars().count() > 320) {
            return Err(ErrorCode::InvalidParams.into());
        }
        let mut vars = variables(&repo, &input.target);
        let pull = !matches!(kind, Candidates::Issue);
        vars["query"] = json!(query);
        vars["people"] = json!(!matches!(kind, Candidates::Labels));
        vars["labels"] = json!(!matches!(kind, Candidates::Reviewers));
        vars["pull"] = json!(pull);
        let answer: Answer = self
            .forge()
            .review_query(&repo, "ForgeCandidates", QUERY, vars)
            .await
            .map_err(failure)?;
        let catalog = answer
            .repository
            .filter(|c| !pull || c.pull_request.is_some())
            .ok_or(ErrorCode::NotFound)?;
        Ok(catalog.decode())
    }
}

impl Catalog {
    fn decode(mut self) -> ForgeCandidates {
        let truncated = self.labels.as_ref().is_some_and(Connection::has_more)
            || self
                .assignable_users
                .as_ref()
                .is_some_and(Connection::has_more);
        let mut labels = BTreeMap::new();
        let mut people = BTreeMap::new();
        let author = self
            .pull_request
            .as_ref()
            .and_then(|p| p.author.as_ref())
            .map(|a| &a.login);
        for user in self
            .assignable_users
            .into_iter()
            .flat_map(Connection::nodes)
        {
            if author.is_some_and(|a| a.eq_ignore_ascii_case(&user.login)) {
                continue;
            }
            people.insert(
                user.login.to_ascii_lowercase(),
                ForgePerson {
                    login: user.login,
                    name: user.name,
                    team: false,
                    requested: false,
                },
            );
        }
        for (applied, rows) in [
            (false, self.labels),
            (
                true,
                self.pull_request.as_mut().and_then(|p| p.labels.take()),
            ),
        ] {
            for label in rows.into_iter().flat_map(Connection::nodes) {
                labels.insert(
                    label.name.to_ascii_lowercase(),
                    ForgeLabel {
                        name: label.name,
                        color: label.color,
                        description: label.description,
                        applied,
                    },
                );
            }
        }
        for request in self
            .pull_request
            .and_then(|p| p.review_requests)
            .into_iter()
            .flat_map(Connection::nodes)
        {
            if let Some(login) = request.login() {
                people
                    .entry(login.to_ascii_lowercase())
                    .or_insert_with(|| ForgePerson {
                        login: login.to_owned(),
                        name: None,
                        team: login.contains('/'),
                        requested: true,
                    })
                    .requested = true;
            }
        }
        ForgeCandidates {
            labels: labels.into_values().collect(),
            people: people.into_values().collect(),
            truncated,
        }
    }
}
