use std::collections::HashMap;

use s1_protocol::model::{ProjectSummary, RepositoryIdentity};

#[derive(Clone, Copy)]
pub struct ProjectMember<'a> {
    pub env_id: &'a str,
    pub project: &'a ProjectSummary,
}

pub struct ProjectGroup<'a> {
    pub key: String,
    pub name: &'a str,
    pub representative: ProjectMember<'a>,
    pub members: Vec<ProjectMember<'a>>,
    pub targets: Vec<ProjectMember<'a>>,
}

fn identity(project: &ProjectSummary) -> Option<&RepositoryIdentity> {
    project.repository_identity.as_ref().filter(|identity| {
        let key = repository_key(identity);
        !project.is_scratch() && !key.is_empty() && !key.contains('\0')
    })
}

fn repository_key(identity: &RepositoryIdentity) -> &str {
    identity
        .origin_key
        .as_deref()
        .unwrap_or(&identity.canonical_key)
}

fn is_repository_root(project: &ProjectSummary) -> bool {
    identity(project).is_some_and(|identity| project.workspace_root == identity.root_path)
}

fn group_name<'a>(project: &'a ProjectSummary, members: &[ProjectMember<'a>]) -> &'a str {
    let first = members[0].project;
    if members
        .iter()
        .all(|member| member.project.name == first.name)
    {
        return &first.name;
    }
    let mut named_roots = members.iter().filter_map(|member| {
        let project = member.project;
        let folder = project.workspace_root.rsplit('/').next()?;
        (is_repository_root(project) && project.name != folder).then_some(project.name.as_str())
    });
    if let Some(name) = named_roots.next()
        && named_roots.all(|other| other == name)
    {
        return name;
    }
    identity(project)
        .and_then(|identity| repository_key(identity).rsplit('/').next())
        .unwrap_or(&project.name)
}

pub fn build_project_groups<'a>(
    projects: impl IntoIterator<Item = ProjectMember<'a>>,
    preferred_env_id: &str,
) -> Vec<ProjectGroup<'a>> {
    let mut index = HashMap::new();
    let mut grouped: Vec<(String, Vec<ProjectMember<'a>>)> = Vec::new();
    for member in projects {
        let project = member.project;
        let key = identity(project).map_or_else(
            || format!("project:{}/{}", member.env_id, project.project_id),
            |identity| format!("repo:{}", repository_key(identity)),
        );
        let position = *index.entry(key.clone()).or_insert_with(|| {
            let position = grouped.len();
            grouped.push((key, Vec::new()));
            position
        });
        grouped[position].1.push(member);
    }

    grouped
        .into_iter()
        .map(|(key, members)| {
            let mut targets: Vec<ProjectMember<'a>> = Vec::new();
            for member in &members {
                match targets
                    .iter_mut()
                    .find(|target| target.env_id == member.env_id)
                {
                    Some(target) => {
                        if !is_repository_root(target.project) && is_repository_root(member.project)
                        {
                            *target = *member;
                        }
                    }
                    None => targets.push(*member),
                }
            }
            let representative = targets
                .iter()
                .copied()
                .find(|target| target.env_id == preferred_env_id)
                .or_else(|| {
                    targets
                        .iter()
                        .copied()
                        .find(|target| is_repository_root(target.project))
                })
                .unwrap_or(members[0]);
            let name = group_name(representative.project, &members);
            ProjectGroup {
                key,
                name,
                representative,
                members,
                targets,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use s1_protocol::ids::ProjectId;
    use s1_protocol::model::{ProjectKind, ProjectSummary, RepositoryIdentity};

    use super::{ProjectMember, build_project_groups};

    fn project(id: &str, path: &str, root: Option<&str>) -> ProjectSummary {
        ProjectSummary {
            project_id: ProjectId::from(id),
            name: path.rsplit('/').next().unwrap().into(),
            workspace_root: path.into(),
            kind: ProjectKind::Workspace,
            repository_identity: root.map(|root| RepositoryIdentity {
                canonical_key: "github.com/owner/repo".into(),
                origin_key: None,
                root_path: root.into(),
            }),
            default_agent_id: None,
            worktree_sparse_patterns_path: None,
            created_at: 0,
            updated_at: 0,
            tracked_folders: Vec::new(),
        }
    }

    #[test]
    fn shared_repository_uses_one_group_and_one_default_checkout_per_machine() {
        let local = project("local-repo", "/src/repo", Some("/src/repo"));
        let nested = project("nested", "/home/repo/packages/ui", Some("/home/repo"));
        let remote = project("remote-repo", "/home/repo", Some("/home/repo"));
        let groups = build_project_groups(
            [
                ProjectMember {
                    env_id: "remote",
                    project: &nested,
                },
                ProjectMember {
                    env_id: "remote",
                    project: &remote,
                },
                ProjectMember {
                    env_id: "local",
                    project: &local,
                },
            ],
            "local",
        );
        let [group] = groups.as_slice() else {
            panic!("expected one repository group")
        };
        assert_eq!(group.key, "repo:github.com/owner/repo");
        assert_eq!(group.name, "repo");
        assert_eq!(group.representative.project.project_id, local.project_id);
        assert_eq!(group.members.len(), 3);
        assert_eq!(
            group
                .targets
                .iter()
                .map(|member| &member.project.project_id)
                .collect::<Vec<_>>(),
            [&remote.project_id, &local.project_id],
        );
    }

    #[test]
    fn origin_forks_are_distinct_and_repository_key_survives_member_removal() {
        let upstream = project("shared", "/src/repo", Some("/src/repo"));
        let mut fork = project("fork", "/home/repo", Some("/home/repo"));
        fork.repository_identity.as_mut().unwrap().origin_key = Some("github.com/fork/repo".into());
        let replica = upstream.clone();
        let primary = ProjectMember {
            env_id: "local",
            project: &upstream,
        };
        let groups = build_project_groups(
            [
                primary,
                ProjectMember {
                    env_id: "remote",
                    project: &replica,
                },
                ProjectMember {
                    env_id: "remote",
                    project: &fork,
                },
            ],
            "local",
        );
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].members.len(), 2);
        assert_eq!(
            groups[0].key,
            build_project_groups([primary], "local")[0].key
        );
        assert_eq!(groups[1].key, "repo:github.com/fork/repo");
    }

    #[test]
    fn scratch_and_projects_without_a_remote_always_have_scoped_keys() {
        let untracked = project("same", "/repo", None);
        let mut scratch = project("scratch", "/scratch", Some("/scratch"));
        scratch.kind = ProjectKind::Scratch;
        let groups = build_project_groups(
            ["local", "remote"].into_iter().flat_map(|env_id| {
                [&untracked, &scratch].map(|project| ProjectMember { env_id, project })
            }),
            "local",
        );
        assert_eq!(groups.len(), 4);
        assert!(groups.iter().all(|group| group.members.len() == 1));
        assert_eq!(groups[0].key, "project:local/same");
        assert_eq!(groups[2].key, "project:remote/same");
    }
}
