use super::*;
use crate::forge::issues::Connection;
use serde::Deserialize;

#[derive(Deserialize)]
struct ViewedAnswer {
    repository: Option<ViewedRepo>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ViewedRepo {
    pull_request: Option<ViewedPull>,
}
#[derive(Deserialize)]
struct ViewedPull {
    files: Connection<File>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    path: String,
    viewer_viewed_state: String,
}

const VIEWED:&str="query PullRequestFilesViewed($owner:String!,$name:String!,$number:Int!,$after:String) {
  repository(owner:$owner,name:$name) { pullRequest(number:$number) {
    files(first:100,after:$after) { nodes { path viewerViewedState } pageInfo { endCursor hasNextPage } }
  } }
}";

impl Engine {
    pub(crate) async fn pull_request_files_viewed(
        &self,
        target: ForgeListTarget,
    ) -> Result<FilesViewed, RpcError> {
        let repo = self.forge_list_repository(&target).await?;
        self.forge()
            .files_viewed(&repo, &target)
            .await
            .map_err(failure)
    }

    pub(crate) async fn pull_request_diff(
        &self,
        input: DiffInput,
    ) -> Result<PullRequestDiff, RpcError> {
        let repo = self.forge_list_repository(&input.target).await?;
        self.forge()
            .scoped_diff(&repo, input)
            .await
            .map_err(failure)
    }
}

impl Forge {
    async fn files_viewed(
        &self,
        repo: &Repository,
        target: &ForgeListTarget,
    ) -> Result<FilesViewed, Error> {
        let mut files = Vec::new();
        let mut vars = variables(repo, target);
        let mut after = None;
        for _ in 0..30 {
            vars["after"] = json!(after);
            let answer: ViewedAnswer = self
                .review_query(repo, "PullRequestFilesViewed", VIEWED, vars.clone())
                .await?;
            let rows = answer
                .repository
                .and_then(|r| r.pull_request)
                .ok_or(Error::NotFound)?
                .files;
            let next = rows.next()?;
            for file in rows.nodes() {
                let state = FileViewedState::parse(&file.viewer_viewed_state.to_ascii_lowercase())
                    .ok_or(Error::Invalid)?;
                files.push(ViewedFile {
                    path: file.path,
                    state,
                });
            }
            if next.is_none() {
                return Ok(FilesViewed {
                    files,
                    truncated: false,
                });
            }
            if next == after {
                return Err(Error::Invalid);
            }
            after = next;
        }
        Ok(FilesViewed {
            files,
            truncated: true,
        })
    }

    pub(in crate::forge) async fn set_viewed(
        &self,
        repo: &Repository,
        id: &str,
        change: SetFilesViewed,
    ) -> Result<(), Error> {
        if change.files.len() > 500 || change.files.iter().any(|f| !valid_text(&f.path, 4096)) {
            return Err(Error::Invalid);
        }
        for files in change.files.chunks(25) {
            let mut variables = json!({"id":id});
            let mut args = String::from("$id:ID!");
            let mut fields = String::new();
            for (i, file) in files.iter().enumerate() {
                variables[format!("path{i}")] = json!(file.path);
                variables[format!("viewed{i}")] = json!(file.viewed);
                args.push_str(&format!(",$path{i}:String!,$viewed{i}:Boolean!"));
                fields.push_str(&format!("
                    mark{i}:markFileAsViewed(input:{{pullRequestId:$id,path:$path{i}}}) @include(if:$viewed{i}) {{clientMutationId}}
                    clear{i}:unmarkFileAsViewed(input:{{pullRequestId:$id,path:$path{i}}}) @skip(if:$viewed{i}) {{clientMutationId}}"));
            }
            let query = format!("mutation SetFileViewed({args}){{{fields}}}");
            let response: serde_json::Map<String, Value> = self
                .review_query(repo, "SetFileViewed", &query, variables)
                .await?;
            if response.len() != files.len() || !response.values().all(Value::is_object) {
                return Err(Error::Invalid);
            }
        }
        Ok(())
    }

    async fn scoped_diff(
        &self,
        repo: &Repository,
        input: DiffInput,
    ) -> Result<PullRequestDiff, Error> {
        let number = input.target.number;
        let commit = if let Some(prefix) = input.commit {
            if !(7..=64).contains(&prefix.len()) || !prefix.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(Error::Invalid);
            }
            let prefix = prefix.to_ascii_lowercase();
            let commits = self.review_commits(repo, number, None).await?;
            let mut matches = commits
                .into_iter()
                .filter(|c| c.sha.to_ascii_lowercase().starts_with(&prefix));
            let sha = matches.next().ok_or(Error::NotFound)?.sha;
            if matches.next().is_some() {
                return Err(Error::Invalid);
            }
            Some(sha)
        } else {
            None
        };
        let page = input
            .cursor
            .as_deref()
            .unwrap_or("1")
            .parse::<u32>()
            .map_err(|_| Error::Invalid)?;
        if !(1..=30).contains(&page) {
            return Err(Error::Invalid);
        }
        let number = number.to_string();
        let path: &[&str] = match commit.as_deref() {
            Some(sha) => &["repos", &repo.owner, &repo.name, "commits", sha],
            None => &["repos", &repo.owner, &repo.name, "pulls", &number, "files"],
        };
        let bytes = self
            .rest(
                &repo.host,
                RestRequest {
                    query: &[("page", &page.to_string()), ("per_page", "100")],
                    ..RestRequest::get(path)
                },
            )
            .await?;
        let files: Vec<RawFile> = if commit.is_some() {
            serde_json::from_slice::<CommitFiles>(&bytes).map(|c| c.files)
        } else {
            serde_json::from_slice(&bytes)
        }
        .map_err(|_| Error::Invalid)?;
        let more = files.len() == 100;
        let files = files
            .into_iter()
            .filter(|file| input.path.as_ref().is_none_or(|p| *p == file.filename))
            .map(|file| PullRequestFile {
                path: file.filename,
                previous_path: file.previous_filename,
                status: file.status,
                additions: file.additions,
                deletions: file.deletions,
                patch: file.patch,
            })
            .collect();
        Ok(PullRequestDiff {
            files,
            next_cursor: (more && page < 30).then(|| (page + 1).to_string()),
            truncated: more,
        })
    }
}

#[derive(Deserialize)]
struct CommitFiles {
    files: Vec<RawFile>,
}
#[derive(Deserialize)]
struct RawFile {
    filename: String,
    previous_filename: Option<String>,
    status: String,
    additions: u32,
    deletions: u32,
    patch: Option<String>,
}
