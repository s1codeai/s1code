use s1_protocol::source_control::{
    SourceControlAppAccessInput, SourceControlAppAccessStatus, SourceControlProviderKind,
    SourceControlRepositoryVisibility,
};

use super::*;

fn github_app_client(base: &Path, address: std::net::SocketAddr, enabled: bool) -> Forge {
    let mut env = fake_path(base);
    env.remove("GH_DEBUG");
    let forge = Forge::new(
        env,
        Clock::default(),
        enabled.then(|| "Iv23fixture".to_owned()),
    );
    assert!(
        forge
            .test_transport
            .set((address, crate::http::loopback().build().unwrap()))
            .is_ok()
    );
    forge
}

fn flow(path: &Path, mode: &str, expires_in: u64) {
    let mut fixture: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    fixture["values"]["device_flow"] = json!({ "mode": mode, "expires_in": expires_in });
    let temporary = path.with_extension("test-tmp");
    fs::write(&temporary, serde_json::to_vec(&fixture).unwrap()).unwrap();
    fs::rename(temporary, path).unwrap();
}

async fn access(forge: &Forge, repository: &str) -> SourceControlAppAccessStatus {
    forge
        .check_app_access(SourceControlAppAccessInput {
            provider: SourceControlProviderKind::GitHub,
            host: "github.com".to_owned(),
            repository: repository.to_owned(),
        })
        .await
        .status
}

#[tokio::test]
async fn github_app_sign_in_refresh_access_and_personal_fallback_are_isolated() {
    use SourceControlAppAccessStatus::{Covered, NotCovered, SignedOut};

    let temp = tempfile::tempdir().unwrap();
    let (_server, address, state) = fixture(temp.path()).await;
    let forge = github_app_client(temp.path(), address, true);
    flow(&state, "approved", 120);

    assert_eq!(access(&forge, "s1-test/demo").await, SignedOut);
    assert_eq!(
        forge.discover().await.source_control_providers[0].app_sign_in,
        Some(true)
    );
    let prompt = forge.start_app_sign_in(" GITHUB.COM ").await.unwrap();
    assert_eq!(prompt.user_code, "TEST-4321");
    assert_eq!(prompt.verification_uri, "https://github.com/login/device");
    assert_eq!(
        forge.wait_app_sign_in("github.com").await.unwrap(),
        "s1-app-account"
    );
    let fixture: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    assert_eq!(fixture["values"]["device_flow"]["refreshes"], 1);

    assert_eq!(
        access(&forge, "https://github.com/S1-ALL/new.git").await,
        Covered
    );
    assert_eq!(
        access(&forge, "git@github.com:S1-Test/app-covered.git").await,
        Covered
    );
    assert_eq!(access(&forge, "s1-test/demo").await, NotCovered);
    let host = GitHubHost::parse("github.com").unwrap();
    let preferred = forge
        .rest(&host, RestRequest::get(&["user"]))
        .await
        .unwrap();
    assert_eq!(
        discovery::viewer_login(&preferred).unwrap(),
        "s1-app-account"
    );
    let fallback = forge.lookup_repository("s1-test/demo", None).await.unwrap();
    assert_eq!(fallback.name_with_owner, "s1-test/demo");

    let preview = forge.publish_preview("published").await.unwrap();
    assert_eq!(preview.destination, "github.com/s1-test/published");
    assert_eq!(preview.account, "s1-test");

    let published = forge
        .create_repository(
            "s1-test/published",
            SourceControlRepositoryVisibility::Private,
        )
        .await
        .unwrap();
    assert_eq!(published.name_with_owner, "s1-test/published");
    assert_eq!(
        fs::read_to_string(temp.path().join("calls"))
            .unwrap()
            .lines()
            .count(),
        1
    );

    let discovery = serde_json::to_string(&forge.discover().await).unwrap();
    let prompt = serde_json::to_string(&prompt).unwrap();
    for secret in [
        "s1-private-device-code",
        "s1-test-app-token",
        "s1-test-app-refresh",
    ] {
        assert!(!discovery.contains(secret));
        assert!(!prompt.contains(secret));
    }
    let restarted_root = tempfile::tempdir().unwrap();
    let restarted = github_app_client(restarted_root.path(), address, true);
    assert_eq!(access(&restarted, "s1-test/app-covered").await, SignedOut);
    forge.cancel_app_sign_in("github.com", true);
    assert_eq!(access(&forge, "s1-test/app-covered").await, SignedOut);
}

#[tokio::test]
async fn github_app_device_wait_reports_disabled_denied_cancelled_and_missing_attempts() {
    let temp = tempfile::tempdir().unwrap();
    let (_server, address, state) = fixture(temp.path()).await;
    let disabled_root = tempfile::tempdir().unwrap();
    let disabled = github_app_client(disabled_root.path(), address, false);
    let forge = github_app_client(temp.path(), address, true);
    assert_eq!(
        disabled.discover().await.source_control_providers[0].app_sign_in,
        None
    );
    assert_eq!(
        disabled
            .start_app_sign_in("github.com")
            .await
            .unwrap_err()
            .params["reason"],
        "unsupported"
    );
    assert_eq!(
        forge
            .start_app_sign_in("git.example.com")
            .await
            .unwrap_err()
            .params["reason"],
        "unsupported"
    );
    assert_eq!(
        forge
            .wait_app_sign_in("github.com")
            .await
            .unwrap_err()
            .params["reason"],
        "not-started"
    );

    flow(&state, "authorization_pending", 3600);
    forge.start_app_sign_in("github.com").await.unwrap();
    forge.cancel_app_sign_in("github.com", false);
    assert_eq!(
        forge
            .wait_app_sign_in("github.com")
            .await
            .unwrap_err()
            .params["reason"],
        "cancelled"
    );

    flow(&state, "access_denied", 3600);
    forge.start_app_sign_in("github.com").await.unwrap();
    assert_eq!(
        forge
            .wait_app_sign_in("github.com")
            .await
            .unwrap_err()
            .params["reason"],
        "denied"
    );
}
