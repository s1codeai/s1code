use super::*;

fn repository(name: &str, private: bool, pushed_at: &str) -> Value {
    json!({
        "full_name": name,
        "html_url": format!("https://github.com/{name}"),
        "ssh_url": format!("git@github.com:{name}.git"),
        "private": private,
        "pushed_at": pushed_at,
    })
}

fn search_route(query: &str, items: Vec<Value>, owner: bool) -> Value {
    let mut params = json!({ "q": [query], "per_page": ["100"] });
    if owner {
        params["sort"] = json!(["updated"]);
        params["order"] = json!(["desc"]);
    }
    json!({"query": params, "body": {"items": items}})
}

#[tokio::test]
async fn search_lists_owner_repositories_by_push_date_and_filters_by_prefix() {
    let temp = tempfile::tempdir().unwrap();
    let (_server, address, state) = fixture(temp.path()).await;
    let forge = Forge::new(fake_path(temp.path()), Clock::default(), None);
    forge
        .test_transport
        .set((address, crate::http::loopback().build().unwrap()))
        .unwrap();
    let items = vec![
        repository("acme/Project-old", false, "2025-01-01T00:00:00Z"),
        repository("acme/other-project", false, "2025-01-03T00:00:00Z"),
        repository("other/project", false, "2025-01-04T00:00:00Z"),
        repository("acme/Project-new", true, "2025-01-02T00:00:00Z"),
    ];
    for (query, qualifier, expected) in [
        (
            "acme/",
            "user:acme",
            vec!["acme/other-project", "acme/Project-new", "acme/Project-old"],
        ),
        (
            "acme/PRO",
            "user:acme pro in:name",
            vec!["acme/Project-new", "acme/Project-old"],
        ),
    ] {
        let route = search_route(qualifier, items.clone(), true);
        fs::write(
            &state,
            json!({"routes": {"GET /search/repositories": route}}).to_string(),
        )
        .unwrap();
        let result = forge.search_repositories(query).await.unwrap().repositories;
        assert_eq!(
            result
                .iter()
                .map(|repo| repo.name_with_owner.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert!(result.iter().any(|repo| repo.private));
        assert!(result.iter().all(|repo| !repo.mine));
    }
}

#[tokio::test]
async fn search_prioritizes_viewer_repositories_and_deduplicates_public_results() {
    let temp = tempfile::tempdir().unwrap();
    let (_server, address, state) = fixture(temp.path()).await;
    let forge = Forge::new(fake_path(temp.path()), Clock::default(), None);
    forge
        .test_transport
        .set((address, crate::http::loopback().build().unwrap()))
        .unwrap();
    let viewer = json!({
        "query": {"affiliation": ["owner,collaborator,organization_member"], "sort": ["pushed"], "per_page": ["100"]},
        "body": [
            repository("acme/Private-project", true, ""),
            repository("acme/Public-project", false, ""),
            repository("project/unrelated", false, ""),
        ],
    });
    let mut public = vec![
        repository("ACME/public-project", false, ""),
        repository("other/secret-project", true, ""),
    ];
    public.extend((0..8).map(|index| repository(&format!("other/project-{index}"), false, "")));
    let fixture = |public| {
        json!({"routes": {
            "GET /user/repos": viewer,
            "GET /search/repositories": search_route("project in:name", public, false),
        }})
    };
    fs::write(&state, fixture(public.clone()).to_string()).unwrap();
    let result = forge
        .search_repositories(" PROJECT ")
        .await
        .unwrap()
        .repositories;
    assert_eq!(result.len(), 8);
    assert_eq!(result[0].name_with_owner, "acme/Private-project");
    assert!(result[0].mine && result[0].private);
    assert_eq!(result[1].name_with_owner, "acme/Public-project");
    assert!(result[1].mine);
    assert_eq!(result[2].name_with_owner, "other/project-0");
    assert_eq!(result[7].name_with_owner, "other/project-5");
    assert!(result[2..].iter().all(|repo| !repo.mine && !repo.private));
    assert_eq!(result[2].url, "https://github.com/other/project-0");
    assert_eq!(result[2].ssh_url, "git@github.com:other/project-0.git");

    public[2]["ssh_url"] = json!("git@foreign.example:other/project-0.git");
    fs::write(&state, fixture(public).to_string()).unwrap();
    assert_eq!(
        forge.search_repositories("project").await.unwrap_err(),
        Error::Invalid
    );
}

#[tokio::test]
async fn search_reports_the_lookup_authentication_reason() {
    let temp = tempfile::tempdir().unwrap();
    let env = fake_path(temp.path());
    s1_provider::testing::install_script(&temp.path().join("bin"), "gh", "#!/bin/sh\nexit 1\n");
    let forge = Forge::new(env, Clock::default(), None);
    for query in ["acme/", "project"] {
        let error = forge.search_repositories(query).await.unwrap_err();
        assert_eq!(
            error.rpc("source_control_repository").params["reason"],
            "unauthenticated"
        );
    }
}
