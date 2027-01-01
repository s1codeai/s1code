use super::*;
use s1_client_core::net::DaemonClient;
use s1_protocol::{
    ops::{Empty, PeerCreate, PeerIssue, PeerList},
    peer::{Access, Create, Issue, Status},
};
use s1_transport::Connection;

struct Linked {
    h: Harness,
    rpc: DaemonClient,
    id: String,
    url: String,
}

impl Linked {
    async fn new(mode: PermissionMode) -> Self {
        let h = paced_harness(Duration::ZERO, mode).await;
        make_live(&h, &h.thread);
        Self::with_harness(h).await
    }

    async fn with_harness(h: Harness) -> Self {
        h.engine.set_paths(DaemonPaths {
            home: h._dir.path().into(),
            ..Default::default()
        });
        let address = s1_daemon::remote::listen(
            h.engine.clone(),
            (std::net::Ipv4Addr::LOCALHOST, 0).into(),
            h._dir.path(),
        )
        .await
        .unwrap();
        let (server, client) = tokio::io::duplex(64 * 1024);
        tokio::spawn(s1_daemon::rpc::server::handle_connection(
            h.engine.clone(),
            Connection::new(server),
        ));
        let (rpc, _events) = DaemonClient::over(Connection::new(client));
        let id = rpc.hello("test").await.unwrap().environment_id.unwrap();
        Self {
            h,
            rpc,
            id,
            url: format!("http://{address}"),
        }
    }

    async fn add(&self, target: &Self, access: Access) {
        let issue = target
            .rpc
            .request::<PeerIssue>(&Issue {
                access,
                label: "test".into(),
            })
            .await
            .unwrap();
        self.rpc
            .request::<PeerCreate>(&Create {
                access,
                urls: vec![target.url.clone()],
                pairing_code: issue.code,
                keep_existing: false,
                allow_lan: false,
                expected_environment_id: Some(target.id.clone()),
            })
            .await
            .unwrap()
            .unwrap();
    }
}

fn route(source: &Linked, target: &Linked, url: &str) {
    edit_link(source, target, |summary| summary["urls"] = json!([url]));
}

fn rename(source: &Linked, target: &Linked, label: &str) {
    edit_link(source, target, |summary| summary["label"] = json!(label));
}

fn edit_link(source: &Linked, target: &Linked, change: impl FnOnce(&mut Value)) {
    use std::fs;
    let link = source
        .h
        ._dir
        .path()
        .join("secrets/peer-links")
        .join(format!("{}.json", target.id));
    let mut record: Value = serde_json::from_slice(&fs::read(&link).unwrap()).unwrap();
    change(&mut record["summary"]);
    fs::write(&link, serde_json::to_vec(&record).unwrap()).unwrap();
}

#[tokio::test]
async fn a_route_outage_keeps_the_same_grant_and_revocation_requires_a_new_one() {
    use s1_protocol::ops::{DeviceRevoke, DevicesList};
    use s1_protocol::remote::DeviceRef;

    let a = Linked::new(PermissionMode::FullAccess).await;
    let b = Linked::new(PermissionMode::FullAccess).await;
    a.add(&b, Access::FullAccess).await;
    let auth = token(&a.h);
    let args = json!({"environmentId": b.id});
    let original = a
        .rpc
        .request::<PeerList>(&Empty {})
        .await
        .unwrap()
        .remove(0);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    route(
        &a,
        &b,
        &format!("http://{}", listener.local_addr().unwrap()),
    );
    let (unavailable, ()) = tokio::join!(
        call(&a.h, &auth, "s1_environment_read", args.clone()),
        async {
            let (stream, _) = listener.accept().await.unwrap();
            drop(stream);
        }
    );
    assert!(
        unavailable["message"]
            .as_str()
            .unwrap()
            .contains("still linked"),
        "{unavailable}"
    );
    let existing = call(&a.h, &auth, "s1_environment_link", args.clone()).await;
    assert_eq!(existing["status"], "linked");
    route(&a, &b, &a.url);
    let different = call(&a.h, &auth, "s1_environment_read", args.clone()).await;
    assert!(
        different["message"]
            .as_str()
            .unwrap()
            .contains("different machine"),
        "{different}"
    );
    route(&a, &b, &b.url);
    let recovered = call(&a.h, &auth, "s1_environment_read", args.clone()).await;
    assert_eq!(recovered["environmentId"], b.id);
    let connected = a
        .rpc
        .request::<PeerList>(&Empty {})
        .await
        .unwrap()
        .remove(0);
    assert_eq!(connected.grant_id, original.grant_id);
    assert_eq!(connected.status, Status::Reachable);
    let device = b
        .rpc
        .request::<DevicesList>(&Empty {})
        .await
        .unwrap()
        .remove(0);
    b.rpc
        .request::<DeviceRevoke>(&DeviceRef { id: device.id })
        .await
        .unwrap();
    let denied = call(&a.h, &auth, "s1_environment_read", args).await;
    assert!(
        denied["message"]
            .as_str()
            .unwrap()
            .contains("s1_environment_link"),
        "{denied}"
    );
    assert_eq!(
        a.rpc.request::<PeerList>(&Empty {}).await.unwrap()[0].status,
        Status::Expired
    );
}

#[tokio::test]
async fn mounted_agents_can_discover_and_use_links_without_restarting_the_session() {
    let a = Linked::new(PermissionMode::ApprovalRequired).await;
    let b = Linked::new(PermissionMode::ApprovalRequired).await;
    let mount =
        a.h.engine
            .mcp()
            .mount(
                &a.h.thread,
                s1_daemon::mcp::Role::Chat,
                s1_protocol::model::AgentKind::Acp,
                &a.h.engine.name(),
            )
            .unwrap();
    let session = |header| Exposed {
        h: &a.h,
        token: mount
            .server
            .authorization
            .strip_prefix("Bearer ")
            .unwrap()
            .to_owned(),
        header,
    };
    let direct = session("");
    let deferred = session("s1code-tool-exposure: deferred\r\n");
    let proxy = session("s1code-tool-exposure: deferred-proxy\r\n");
    let tools = direct.listed().await;
    for name in [
        "s1_environment_links",
        "s1_environment_link",
        "s1_environment_unlink",
        "s1_thread_handoff",
    ] {
        assert!(tools.iter().any(|tool| tool == name), "{name}");
        for session in [&deferred, &proxy] {
            let result = session.call("tool_search", json!({"query":name})).await;
            assert!(found(&result).contains(&name), "{result}");
        }
    }
    let list = |result: Value| result["result"]["structuredContent"]["links"].clone();
    let proxy_list = || {
        proxy.call(
            "tool_call",
            json!({"name":"s1_environment_links","arguments":{}}),
        )
    };
    assert_eq!(list(proxy_list().await), json!([]));
    a.add(&b, Access::ReadOnly).await;
    for result in [
        direct.call("s1_environment_links", json!({})).await,
        deferred.call("s1_environment_links", json!({})).await,
        proxy_list().await,
    ] {
        assert_eq!(list(result)[0]["environmentId"], b.id);
    }
    let remote = || {
        proxy.call(
            "tool_call",
            json!({
                "name":"s1_thread_read",
                "arguments":{"environmentId":b.id,"threadId":b.h.thread.thread_id}
            }),
        )
    };
    assert_eq!(
        remote().await["result"]["structuredContent"]["thread"]["threadId"],
        b.h.thread.thread_id.as_str()
    );
    a.rpc
        .request::<s1_protocol::ops::PeerRemove>(&s1_protocol::peer::Remove {
            expected_grant_id: None,
            environment_id: b.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(list(proxy_list().await), json!([]));
    assert_eq!(remote().await["result"]["isError"], true);
}

#[tokio::test]
async fn another_machine_can_read_but_not_mutate_an_unrelated_thread_through_a_limited_link() {
    let a = Linked::new(PermissionMode::FullAccess).await;
    let b = Linked::new(PermissionMode::ApprovalRequired).await;
    a.add(&b, Access::ApprovalRequired).await;
    let credential = token(&a.h);
    let read = call(
        &a.h,
        &credential,
        "s1_thread_read",
        json!({"environmentId":b.id,"threadId":b.h.thread.thread_id}),
    )
    .await;
    assert_eq!(
        read["thread"]["threadId"],
        b.h.thread.thread_id.as_str(),
        "{read}"
    );
    let rename=call(&a.h,&credential,"s1_thread_update",json!({"environmentId":b.id,"threadId":b.h.thread.thread_id,"action":"rename","title":"Changed elsewhere"})).await;
    assert_eq!(rename["code"], "capability_denied", "{rename}");
    assert_eq!(
        b.h.engine
            .store()
            .thread(&b.h.thread.thread_id)
            .unwrap()
            .title,
        "Parent"
    );
    let links = call(&a.h, &credential, "s1_environment_links", json!({})).await;
    assert_eq!(links["links"][0]["environmentId"], b.id, "{links}");
    assert_eq!(links["links"][0]["status"], "reachable");
    assert!(links["links"][0].get("urls").is_none());
    let removed = call(
        &a.h,
        &credential,
        "s1_environment_unlink",
        json!({"environmentId":b.id}),
    )
    .await;
    assert_eq!(removed["endedThere"], true, "{removed}");
    assert!(
        a.rpc
            .request::<PeerList>(&Empty {})
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_read_only_call_refusal_cannot_expire_a_working_link() {
    let a = Linked::new(PermissionMode::FullAccess).await;
    let b = Linked::new(PermissionMode::ApprovalRequired).await;
    a.add(&b, Access::ReadOnly).await;
    let credential = token(&a.h);
    let denied = call(
        &a.h,
        &credential,
        "s1_thread_interrupt",
        json!({"environmentId":b.id,"threadId":b.h.thread.thread_id}),
    )
    .await;
    assert_eq!(
        a.rpc.request::<PeerList>(&Empty {}).await.unwrap()[0].status,
        Status::Reachable
    );
    assert_eq!(denied["code"], "capability_denied", "{denied}");
    let projects = call(
        &a.h,
        &credential,
        "s1_workspace_list",
        json!({"environmentId":b.id}),
    )
    .await;
    assert_eq!(
        projects["projects"][0]["id"],
        b.h.thread.project_id.as_str(),
        "{projects}"
    );
}

#[tokio::test]
async fn a_link_can_manage_its_own_launch_but_cannot_raise_its_mode_or_use_another_link() {
    let a = Linked::new(PermissionMode::AutoAcceptEdits).await;
    let b = Linked::new(PermissionMode::ApprovalRequired).await;
    a.add(&b, Access::ApprovalRequired).await;
    b.add(&a, Access::FullAccess).await;
    let credential = token(&a.h);
    let kind = "s1_thread_launch";
    let mut args = json!({"environmentId":b.id,"projectId":b.h.thread.project_id,"title":"On the other machine","clientRequestId":"session","runtimeMode":"auto-accept-edits"});
    let denied = call(&a.h, &credential, kind, args.clone()).await;
    assert_eq!(denied["code"], "runtime_mode_escalation_denied", "{denied}");
    args["runtimeMode"] = json!("approval-required");
    let launch = call(&a.h, &credential, kind, args.clone()).await;
    let id = launch["threadId"]
        .as_str()
        .unwrap_or_else(|| panic!("{launch}"));
    let replay = call(&a.h, &credential, kind, args).await;
    assert_eq!(replay["threadId"], id);
    let created =
        b.h.engine
            .store()
            .thread(&s1_protocol::ids::ThreadId::from_raw(id))
            .unwrap();
    assert_eq!(created.permission_mode, PermissionMode::ApprovalRequired);
    assert!(created.remote_parent.is_none());
    call(
        &a.h,
        &credential,
        "s1_thread_update",
        json!({"environmentId":b.id,"threadId":id,"action":"rename","title":"Owned"}),
    )
    .await;
    assert_eq!(
        b.h.engine.store().thread(&created.thread_id).unwrap().title,
        "Owned"
    );
    make_live(&b.h, &created);
    let forwarded = call(
        &b.h,
        &token_for(&b.h, &created),
        "s1_workspace_list",
        json!({"environmentId":a.id}),
    )
    .await;
    assert_eq!(forwarded["code"], "capability_denied", "{forwarded}");
    let target =
        json!({"environmentId":a.id, "projectId":a.h.thread.project_id, "model":"profile"});
    for destination in [target.clone(), json!(target.to_string())] {
        let rejected = call(
            &b.h,
            &token_for(&b.h, &created),
            "delegate_task",
            json!({"task":"Check the project","target":destination}),
        )
        .await;
        assert_eq!(rejected["code"], "capability_denied", "{rejected}");
    }
}

#[tokio::test]
async fn requesting_a_machine_shows_one_card_then_reuses_an_existing_link() {
    let a = Linked::new(PermissionMode::ApprovalRequired).await;
    let b = Linked::new(PermissionMode::ApprovalRequired).await;
    let auth = token(&a.h);
    let args = json!({"environmentId":b.id,"hint":"build server","reason":"Run the tests","clientRequestId":"pick-server"});
    let ask = call(&a.h, &auth, "s1_environment_link", args.clone()).await;
    assert_eq!(ask["status"], "pending", "{ask}");
    assert_eq!(
        ask,
        call(&a.h, &auth, "s1_environment_link", args.clone()).await
    );
    let history = a.h.engine.store().timeline(&a.h.thread.thread_id).unwrap();
    let cards: Vec<_> = history
        .iter()
        .filter(|item| item.body.kind() == "link_request")
        .collect();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].item_id.as_str(), ask["turnItemId"]);
    assert!(
        a.rpc
            .request::<PeerList>(&Empty {})
            .await
            .unwrap()
            .is_empty()
    );
    a.add(&b, Access::ReadOnly).await;
    let answer = call(&a.h, &auth, "s1_environment_link", args).await;
    assert_eq!(answer["status"], "linked", "{answer}");
    assert_eq!(answer["environmentId"], b.id);
    assert_eq!(answer["access"], "read-only");
    let recorded =
        a.h.engine
            .store()
            .item(&a.h.thread.thread_id, &cards[0].item_id)
            .unwrap()
            .unwrap();
    assert!(recorded.status.is_terminal());
}

#[tokio::test]
async fn naming_a_machine_that_is_already_linked_never_asks_to_link_it_again() {
    let a = Linked::new(PermissionMode::FullAccess).await;
    let b = Linked::new(PermissionMode::FullAccess).await;
    let auth = token(&a.h);
    a.add(&b, Access::FullAccess).await;
    rename(&a, &b, "Studio Mac mini");
    for hint in [
        "Studio Mac mini",
        "studio-mac-mini",
        "the Studio Mac mini (macOS)",
        "Mac mini",
    ] {
        let answer = call(&a.h, &auth, "s1_environment_link", json!({"hint":hint})).await;
        assert_eq!(answer["status"], "linked", "{hint}: {answer}");
        assert_eq!(answer["environmentId"], b.id, "{hint}");
    }
    for hint in ["MacBook Pro", "Studio Linux", "mini PC", "?"] {
        let answer = call(&a.h, &auth, "s1_environment_link", json!({"hint":hint})).await;
        assert_eq!(answer["status"], "pending", "{hint}: {answer}");
    }
    let c = Linked::new(PermissionMode::FullAccess).await;
    a.add(&c, Access::FullAccess).await;
    rename(&a, &c, "Office Mac mini");
    let ambiguous = call(
        &a.h,
        &auth,
        "s1_environment_link",
        json!({"hint":"Mac mini"}),
    )
    .await;
    assert_eq!(ambiguous["status"], "pending", "{ambiguous}");
    let exact = call(
        &a.h,
        &auth,
        "s1_environment_link",
        json!({"hint":"Office Mac mini"}),
    )
    .await;
    assert_eq!(exact["environmentId"], c.id, "{exact}");
}

#[tokio::test]
async fn asking_again_for_the_same_machine_keeps_one_card() {
    let a = Linked::new(PermissionMode::FullAccess).await;
    let b = Linked::new(PermissionMode::FullAccess).await;
    let auth = token(&a.h);
    let cards = || {
        let items = a.h.engine.store().timeline(&a.h.thread.thread_id).unwrap();
        items
            .into_iter()
            .filter(|item| item.body.kind() == "link_request")
            .collect::<Vec<_>>()
    };
    a.add(&b, Access::FullAccess).await;
    rename(&a, &b, "Studio Mac mini");
    edit_link(&a, &b, |summary| summary["status"] = json!("expired"));
    let by_name = call(
        &a.h,
        &auth,
        "s1_environment_link",
        json!({"hint":"Studio Mac mini"}),
    )
    .await;
    assert_eq!(by_name["status"], "pending", "{by_name}");
    for again in [
        json!({"environmentId":b.id}),
        json!({"hint":"mac mini","reason":"Run the tests"}),
    ] {
        assert_eq!(
            call(&a.h, &auth, "s1_environment_link", again).await,
            by_name
        );
    }
    let other = call(
        &a.h,
        &auth,
        "s1_environment_link",
        json!({"hint":"Office PC"}),
    )
    .await;
    assert_ne!(other, by_name);
    assert_eq!(
        call(
            &a.h,
            &auth,
            "s1_environment_link",
            json!({"hint":"office pc"})
        )
        .await,
        other
    );
    assert_eq!(cards().len(), 2);
    let machine = serde_json::to_value(&cards()[0].body).unwrap();
    assert!(machine.to_string().contains(&b.id), "{machine}");

    edit_link(&a, &b, |summary| summary["status"] = json!("reachable"));
    let linked = call(
        &a.h,
        &auth,
        "s1_environment_link",
        json!({"environmentId":b.id}),
    )
    .await;
    assert_eq!(linked["status"], "linked", "{linked}");
    assert!(cards()[0].status.is_terminal());
}

#[tokio::test]
async fn an_agent_cannot_put_credentials_in_a_machine_request() {
    let a = Linked::new(PermissionMode::ApprovalRequired).await;
    let auth = token(&a.h);
    for url in [
        "https://host.test/pair#token=private",
        "https://user:private@host.test",
        "http://outside.test",
        "https://host.test/?token=private",
    ] {
        let answer = call(&a.h, &auth, "s1_environment_link", json!({"url":url})).await;
        assert_eq!(answer["code"], "invalid_request", "{answer}");
        assert!(!answer.to_string().contains("private"));
    }
    assert!(
        !a.h.engine
            .store()
            .timeline(&a.h.thread.thread_id)
            .unwrap()
            .iter()
            .any(|item| item.body.kind() == "link_request")
    );
}

#[tokio::test]
async fn a_signed_in_user_can_answer_once_and_only_the_outcome_reaches_the_agent() {
    use s1_protocol::ids::ItemId;
    use s1_protocol::ops::PeerAnswer;
    use s1_protocol::peer::{Answer, Decision};
    let a = Linked::with_harness(
        paced_harness(Duration::from_millis(100), PermissionMode::ApprovalRequired).await,
    )
    .await;
    start_parent_turn(&a.h).await;
    let b = Linked::new(PermissionMode::FullAccess).await;
    a.add(&b, Access::Auto).await;
    let auth = token(&a.h);
    let args = json!({"hint":"Ubuntu","reason":"check the build","clientRequestId":"ask-once"});
    let pending = call(&a.h, &auth, "s1_environment_link", args.clone()).await;
    assert_eq!(pending["status"], "pending", "{pending}");
    let item = ItemId::from_raw(pending["turnItemId"].as_str().unwrap());
    let thread = &a.h.thread.thread_id;
    let answer = Answer {
        thread_id: thread.clone(),
        item_id: item.clone(),
        decision: Decision::UseExisting {
            environment_id: b.id.clone(),
        },
    };
    let (first, second) = tokio::join!(
        a.rpc.request::<PeerAnswer>(&answer),
        a.rpc.request::<PeerAnswer>(&answer)
    );
    assert_ne!(first.is_ok(), second.is_ok(), "{first:?} {second:?}");
    let saved = a.h.engine.store().item(thread, &item).unwrap().unwrap();
    assert!(saved.status.is_terminal());
    let text = serde_json::to_string(&saved).unwrap();
    assert!(text.contains(&b.id) && text.contains("linked"));
    assert!(!text.contains("pairing_code") && !text.contains("access_token"));
    let received = call(&a.h, &auth, "s1_environment_link", args).await;
    assert_eq!(received["status"], "linked", "{received}");
    let queue = a.h.engine.store().queued(thread).unwrap();
    let wakes: Vec<_> = queue
        .iter()
        .filter(|entry| s1_daemon::mcp::wake::is_wake(entry))
        .collect();
    assert_eq!(wakes.len(), 1);
    assert!(wakes[0].text.contains(&b.id));
    assert!(wakes[0].text.contains("target.environmentId"));
    assert!(wakes[0].text.contains("only when the user asks to move"));
    assert!(!wakes[0].text.contains(&b.url));
}

#[tokio::test]
async fn a_linked_task_matches_the_repository_before_either_machine_opens_the_sidebar() {
    use s1_protocol::ids::ThreadId;

    let parent = Linked::new(PermissionMode::FullAccess).await;
    let remote = Linked::new(PermissionMode::FullAccess).await;
    for (node, url) in [
        (&parent, "git@github.com:example/atlas.git"),
        (&remote, "https://github.com/example/atlas.git"),
    ] {
        let root = node.h._dir.path();
        git(root, &["init", "-q", "-b", "main"]).await;
        git(root, &["remote", "add", "origin", url]).await;
    }
    parent.add(&remote, Access::ApprovalRequired).await;
    let auth = token(&parent.h);
    let listed = call(
        &parent.h,
        &auth,
        "s1_workspace_list",
        json!({"environmentId":remote.id}),
    )
    .await;
    let project = &listed["projects"][0];
    assert_eq!(
        project["repositoryIdentity"]["canonicalKey"], "github.com/example/atlas",
        "{listed}"
    );
    let read = call(
        &parent.h,
        &auth,
        "s1_workspace_read",
        json!({"environmentId":remote.id,"projectId":project["id"]}),
    )
    .await;
    assert_eq!(project, &read);
    let args = json!({"task":"Check the checkout", "mode":"wait", "timeoutMs":12000,
        "target":{"environmentId":remote.id,"providerInstanceId":"fake","model":"profile"}});
    let reply = call(&parent.h, &auth, "delegate_task", args.clone()).await;
    assert_eq!(reply["status"], "completed", "{reply}");
    let child = remote
        .h
        .engine
        .store()
        .thread(&ThreadId::from_raw(
            reply["childThreadId"].as_str().unwrap(),
        ))
        .unwrap();
    assert_eq!(child.project_id, remote.h.thread.project_id);
    let origin = child.remote_parent.unwrap();
    assert_eq!(origin.environment_id, parent.id);
    assert_eq!(origin.thread_id, parent.h.thread.thread_id);
    for (include, listed) in [(false, false), (true, true)] {
        let list = json!({"environmentId":remote.id,"includeSubagents":include});
        let threads = call(&parent.h, &auth, "s1_thread_list", list).await;
        assert_eq!(
            threads["threads"]
                .as_array()
                .unwrap()
                .iter()
                .any(|thread| thread["threadId"] == child.thread_id.as_str()),
            listed,
            "{threads}"
        );
    }
    let other = real_dir(remote.h._dir.path(), "nested");
    remote
        .h
        .engine
        .store()
        .create_project(&other, "subfolder", None, now_ms())
        .unwrap();
    let ambiguous = call(&parent.h, &auth, "delegate_task", args).await;
    assert_eq!(ambiguous["code"], "target_required", "{ambiguous}");
    let root = remote.h._dir.path();
    git(root, &["remote", "rename", "origin", "upstream"]).await;
    git(
        root,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/other/atlas.git",
        ],
    )
    .await;
    let task = call(&parent.h, &auth, "delegate_task", json!({
        "task":"Do not use the unrelated fork", "target":{ "environmentId": remote.id, "model":"profile" }
    })).await;
    assert_eq!(task["code"], "target_required", "{task}");
    assert!(
        task["message"]
            .as_str()
            .unwrap()
            .contains("No matching remote checkout"),
        "{task}"
    );
}

#[tokio::test]
async fn archiving_a_chat_finishes_its_subagent_chat_on_the_linked_machine() {
    use s1_protocol::ids::ThreadId;
    use s1_protocol::ops::{SettingsUpdate, ThreadUpdateParams};

    let parent = Linked::new(PermissionMode::FullAccess).await;
    let remote = Linked::new(PermissionMode::FullAccess).await;
    parent.add(&remote, Access::FullAccess).await;
    let args = json!({"task":"Check the disk", "mode":"wait", "timeoutMs":12000,
        "target":{"scratch":true,"environmentId":remote.id,"providerInstanceId":"fake","model":"profile"}});
    let reply = call(&parent.h, &token(&parent.h), "delegate_task", args).await;
    assert_eq!(reply["status"], "completed", "{reply}");
    let child = ThreadId::from_raw(reply["childThreadId"].as_str().unwrap());
    let done = || {
        let row = remote.h.engine.store().thread(&child).unwrap();
        row.organization.is_done()
    };
    assert!(!done());

    let engine = &parent.h.engine;
    engine.start_chat_retention();
    let mut events = remote.h.engine.hub().subscribe_env();
    engine
        .update_thread(&ThreadUpdateParams {
            archived: Some(true),
            ..ThreadUpdateParams::new(parent.h.thread.thread_id.clone())
        })
        .await
        .unwrap();
    let sooner = json!({"chat_retention":{"archive_after_days":20}});
    parent
        .rpc
        .request::<SettingsUpdate>(&serde_json::from_value(sooner).unwrap())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        while !done() {
            events.recv().await.unwrap();
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_remote_target_cannot_silently_turn_a_batch_into_local_work() {
    let parent = Linked::new(PermissionMode::FullAccess).await;
    let remote = Linked::new(PermissionMode::FullAccess).await;
    let auth = token(&parent.h);
    let batch = json!({"threads":[
        {"title":"First"},
        {"title":"Second","target":{"environmentId":remote.id,"projectId":remote.h.thread.project_id}}
    ]});
    let rejected = call(&parent.h, &auth, "create_threads", batch).await;
    assert_eq!(rejected["code"], "invalid_request", "{rejected}");
    let listed = call(&parent.h, &auth, "s1_thread_list", json!({})).await;
    assert!(
        !listed["threads"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["title"] == "First" || t["title"] == "Second")
    );
}

#[tokio::test]
async fn a_folder_query_can_explicitly_run_outside_the_calling_repository() {
    let parent = Linked::new(PermissionMode::FullAccess).await;
    let remote = Linked::new(PermissionMode::FullAccess).await;
    parent.add(&remote, Access::ApprovalRequired).await;
    let auth = token(&parent.h);
    for target in [
        json!({"scratch":true}),
        json!({"scratch":true, "environmentId":remote.id, "projectId": remote.h.thread.project_id}),
    ] {
        let rejected = call(
            &parent.h,
            &auth,
            "delegate_task",
            json!({"task":"List ~/Documents","target":target}),
        )
        .await;
        assert_eq!(rejected["code"], "invalid_request", "{rejected}");
    }
    let params = json!({"task":"List ~/Documents", "mode":"wait", "timeoutMs":12000,
        "target":{"scratch":true,"environmentId":remote.id,"model":"profile"}});
    let reply = call(&parent.h, &auth, "delegate_task", params).await;
    assert_eq!(reply["status"], "completed", "{reply}");
    let store = remote.h.engine.store();
    let id = s1_protocol::ids::ThreadId::from_raw(reply["childThreadId"].as_str().unwrap());
    assert!(
        store
            .project(&store.thread(&id).unwrap().project_id)
            .unwrap()
            .is_scratch()
    );
}

#[tokio::test]
async fn a_remote_folder_query_requires_an_agent_on_the_destination() {
    use s1_protocol::settings::{AgentSettings, SettingsUpdateParams};

    let parent = Linked::new(PermissionMode::FullAccess).await;
    let remote = Linked::new(PermissionMode::FullAccess).await;
    parent.add(&remote, Access::ApprovalRequired).await;
    let auth = token(&parent.h);
    let before = remote.h.engine.store().threads().unwrap();
    for (mut target, code) in [
        (
            json!({"providerInstanceId":"absent","model":"profile"}),
            "provider_unavailable",
        ),
        (
            json!({"driverKind":"codex","model":"profile"}),
            "provider_unavailable",
        ),
        (
            json!({"driverKind":"codex","providerInstanceId":"fake","model":"profile"}),
            "invalid_request",
        ),
        (
            json!({"providerInstanceId":"fake","model":"missing"}),
            "model_unavailable",
        ),
    ] {
        target["environmentId"] = json!(remote.id);
        target["scratch"] = json!(true);
        let result = call(
            &parent.h,
            &auth,
            "delegate_task",
            json!({"task":"List ~/Documents", "target":target}),
        )
        .await;
        assert_eq!(result["code"], code, "{result}");
        if code == "provider_unavailable" {
            let message = result["message"].as_str().unwrap();
            assert!(
                message.contains("orchestrator_capabilities") && message.contains("environmentId"),
                "{result}"
            );
        }
    }
    let mut agent = AgentSettings::new("fake");
    agent.enabled = false;
    remote
        .rpc
        .request::<s1_protocol::ops::SettingsUpdate>(&SettingsUpdateParams {
            agents: vec![agent],
            ..Default::default()
        })
        .await
        .unwrap();
    let disabled = call(
        &parent.h,
        &auth,
        "delegate_task",
        json!({"task":"List ~/Documents", "target":{"environmentId":remote.id, "scratch":true, "model":"profile"}}),
    ).await;
    assert_eq!(disabled["code"], "provider_unavailable", "{disabled}");
    assert_eq!(remote.h.engine.store().threads().unwrap(), before);
    let store = parent.h.engine.store();
    let thread = &parent.h.thread.thread_id;
    assert!(store.tasks_for_parent(thread).unwrap().is_empty());
    assert!(
        !store
            .timeline(thread)
            .unwrap()
            .iter()
            .any(|item| matches!(item.body.kind(), "handoff_request" | "link_request"))
    );
}

#[tokio::test]
async fn a_machine_task_from_scratch_stays_in_this_chat_without_picking_a_remote_repo() {
    use s1_protocol::ids::ThreadId;

    let mut parent = Linked::new(PermissionMode::FullAccess).await;
    let remote = Linked::new(PermissionMode::ApprovalRequired).await;
    parent.add(&remote, Access::ApprovalRequired).await;
    let scratch = call(
        &parent.h,
        &token(&parent.h),
        "s1_thread_launch",
        json!({"title":"Files on my laptop","scratch":true}),
    )
    .await;
    let thread = ThreadId::from_raw(scratch["threadId"].as_str().unwrap());
    parent.h.thread = parent.h.engine.store().thread(&thread).unwrap();
    make_live(&parent.h, &parent.h.thread);
    let auth = token(&parent.h);
    let args = json!({"task":"List ~/Documents", "mode":"wait", "timeoutMs":12000,
        "target":{"environmentId":remote.id,"providerInstanceId":"fake","model":"profile"}});
    let reply = call(&parent.h, &auth, "delegate_task", args).await;
    assert_eq!(reply["status"], "completed", "{reply}");
    assert_eq!(reply["remoteChild"]["environmentId"], remote.id);
    let store = remote.h.engine.store();
    let child = store
        .thread(&ThreadId::from_raw(
            reply["childThreadId"].as_str().unwrap(),
        ))
        .unwrap();
    assert!(store.project(&child.project_id).unwrap().is_scratch());
    assert_eq!(child.permission_mode, PermissionMode::ApprovalRequired);
    assert!(
        !parent
            .h
            .engine
            .store()
            .timeline(&thread)
            .unwrap()
            .iter()
            .any(|item| item.body.kind() == "handoff_request")
    );
}

#[tokio::test]
async fn a_remote_delegate_runs_in_the_named_project_and_replays_as_one_task() {
    let parent = Linked::new(PermissionMode::FullAccess).await;
    let remote = Linked::new(PermissionMode::ApprovalRequired).await;
    parent.add(&remote, Access::ApprovalRequired).await;
    let auth = token(&parent.h);
    let args = json!({"task":"Test the remote build","title":"Remote build","clientRequestId":"named",
        "mode":"wait","timeoutMs":12000,
        "target":{"environmentId":remote.id,"projectId":remote.h.thread.project_id,"providerInstanceId":"fake","model":"profile"}});
    let reply = call(&parent.h, &auth, "delegate_task", args.clone()).await;
    assert_eq!(reply["status"], "completed", "{reply}");
    let child = reply["childThreadId"].as_str().unwrap();
    assert_eq!(reply["remoteChild"]["environmentId"], remote.id);
    assert_eq!(reply["remoteChild"]["threadId"], child);
    assert!(reply["link"].as_str().unwrap().contains(&remote.id));
    assert!(!reply["summary"].as_str().unwrap().trim().is_empty());
    let peer = remote
        .h
        .engine
        .store()
        .thread(&s1_protocol::ids::ThreadId::from_raw(child))
        .unwrap();
    assert_eq!(peer.permission_mode, PermissionMode::ApprovalRequired);
    assert_eq!(peer.project_id, remote.h.thread.project_id);
    assert!(parent.h.engine.store().thread(&peer.thread_id).is_err());
    let replay = call(&parent.h, &auth, "delegate_task", args).await;
    assert_eq!(replay["taskId"], reply["taskId"]);
    assert_eq!(replay["childThreadId"], reply["childThreadId"]);
    let status = call(
        &parent.h,
        &auth,
        "task_status",
        json!({"taskId":reply["taskId"]}),
    )
    .await;
    assert_eq!(status["status"], "completed", "{status}");
    assert_eq!(status["summary"], reply["summary"]);
    assert_eq!(
        parent
            .h
            .engine
            .store()
            .tasks_for_parent(&parent.h.thread.thread_id)
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn a_conversation_without_a_title_can_still_send_a_task_to_another_machine() {
    let mut h = paced_harness(Duration::ZERO, PermissionMode::FullAccess).await;
    h.thread = h
        .engine
        .store()
        .create_thread(
            NewThread {
                project_id: h.thread.project_id.clone(),
                parent_thread_id: None,
                title: String::new(),
                agent_id: "fake".into(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode: PermissionMode::FullAccess,
                interaction_mode: Default::default(),
                created_by: Default::default(),
                creation_source: Default::default(),
            },
            now_ms(),
        )
        .unwrap();
    make_live(&h, &h.thread);
    let parent = Linked::with_harness(h).await;
    let remote = Linked::new(PermissionMode::FullAccess).await;
    parent.add(&remote, Access::FullAccess).await;
    let reply = call(&parent.h, &token(&parent.h), "delegate_task", json!({
        "task":"Test the remote build","mode":"wait","timeoutMs":12000,
        "target":{"environmentId":remote.id,"projectId":remote.h.thread.project_id,"providerInstanceId":"fake","model":"profile"}
    }))
    .await;
    assert_eq!(reply["status"], "completed", "{reply}");
    let child = s1_protocol::ids::ThreadId::from_raw(reply["childThreadId"].as_str().unwrap());
    assert_eq!(
        remote.h.engine.store().thread(&child).unwrap().title,
        "Test the remote build"
    );
}

#[tokio::test]
async fn cloud_and_linked_machine_delegation_are_distinct_destinations() {
    let parent = Linked::new(PermissionMode::FullAccess).await;
    let remote = Linked::new(PermissionMode::FullAccess).await;
    parent.add(&remote, Access::FullAccess).await;
    let auth = token(&parent.h);
    let local = call(&parent.h, &auth, "orchestrator_capabilities", json!({})).await;
    assert_eq!(
        local["providers"][0]["isolations"],
        json!(["shared", "worktree", "cloud"])
    );
    let linked = call(
        &parent.h,
        &auth,
        "orchestrator_capabilities",
        json!({"environmentId":remote.id}),
    )
    .await;
    let request = json!({"task":"Choose one destination", "isolation":"cloud",
        "target":{"environmentId":remote.id,"projectId":remote.h.thread.project_id}});
    let rejected = call(&parent.h, &auth, "delegate_task", request).await;
    assert_eq!(rejected["code"], "invalid_request", "{rejected}");
    assert!(
        rejected.to_string().contains("target.environmentId"),
        "{rejected}"
    );
    assert!(
        parent
            .h
            .engine
            .store()
            .tasks_for_parent(&parent.h.thread.thread_id)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        linked["providers"][0]["isolations"],
        json!(["shared", "worktree"]),
        "{linked}"
    );
    assert!(
        !linked["providers"][0]["constraints"]
            .to_string()
            .contains("cloud")
    );
}

#[tokio::test]
async fn remote_delegation_will_not_guess_a_project_or_use_an_unwritable_link() {
    let parent = Linked::new(PermissionMode::ApprovalRequired).await;
    let remote = Linked::new(PermissionMode::FullAccess).await;
    parent.add(&remote, Access::ReadOnly).await;
    let auth = token(&parent.h);
    let capabilities = call(
        &parent.h,
        &auth,
        "orchestrator_capabilities",
        json!({"environmentId":remote.id}),
    )
    .await;
    let provider = &capabilities["providers"][0];
    assert_eq!(provider["canRunChildTask"], false, "{capabilities}");
    assert_eq!(provider["canRunCrossProviderChildTask"], false);
    assert_eq!(provider["isolations"], json!([]));
    assert!(provider["constraints"].to_string().contains("read-only"));
    let mut args = json!({"task":"Check it","target":{"environmentId":remote.id,"projectId":remote.h.thread.project_id}});
    let limited = call(&parent.h, &auth, "delegate_task", args.clone()).await;
    assert_eq!(limited["code"], "capability_denied", "{limited}");
    parent.add(&remote, Access::FullAccess).await;
    let granted = call(
        &parent.h,
        &auth,
        "orchestrator_capabilities",
        json!({"environmentId":remote.id}),
    )
    .await;
    assert_eq!(granted["providers"][0]["canRunChildTask"], true);
    assert_eq!(
        granted["providers"][0]["runtimeModes"],
        json!(["approval-required"])
    );
    args["target"].as_object_mut().unwrap().remove("projectId");
    let ambiguous = call(&parent.h, &auth, "delegate_task", args).await;
    assert_eq!(ambiguous["code"], "target_required", "{ambiguous}");
    assert!(
        parent
            .h
            .engine
            .store()
            .tasks_for_parent(&parent.h.thread.thread_id)
            .unwrap()
            .is_empty()
    );
}

async fn waiting_task(
    parent: &Linked,
    peer: &Linked,
    auth: &str,
) -> (s1_protocol::ids::TaskId, s1_protocol::ids::ThreadId) {
    let result=call(&parent.h,auth,"delegate_task",json!({"task":"Hold the remote thread","mode":"async",
        "target":{"environmentId":peer.id,"projectId":peer.h.thread.project_id,"driverKind":"fake","model":"steer"}})).await;
    let task = s1_protocol::ids::TaskId::from_raw(
        result["taskId"]
            .as_str()
            .unwrap_or_else(|| panic!("{result}")),
    );
    let child = s1_protocol::ids::ThreadId::from_raw(result["childThreadId"].as_str().unwrap());
    let mut frames = peer.h.engine.hub().subscribe_thread(&child);
    until_active_run(&peer.h, &mut frames, &child).await;
    (task, child)
}

#[tokio::test]
async fn cancelling_a_remote_task_interrupts_its_run_and_does_not_wake_the_parent() {
    let a = Linked::new(PermissionMode::ApprovalRequired).await;
    let b = Linked::new(PermissionMode::FullAccess).await;
    a.add(&b, Access::ApprovalRequired).await;
    let auth = token(&a.h);
    let (task, child) = waiting_task(&a, &b, &auth).await;
    let store = a.h.engine.store();
    let parent = &a.h.thread.thread_id;
    let running = store.task(&task).unwrap().unwrap();
    let row = s1_protocol::item::Item::new(
        running.parent_run_id.unwrap(),
        s1_protocol::item::ItemStatus::Completed,
        s1_protocol::item::ItemBody::Delegation {
            task_id: task.clone(),
            child_thread_id: Some(child.clone()),
            child_environment_id: Some(b.id.clone()),
            task_status: DelegationStatus::Starting,
            task: running.task,
            agent_id: "fake".into(),
            conclusion: None,
        },
        now_ms(),
    );
    store
        .append(
            parent,
            &s1_protocol::event::ThreadEvent::for_item(row.clone()),
            now_ms(),
        )
        .unwrap();
    let mut signal = a.h.engine.notices().subscribe();
    let result = call(&a.h, &auth, "task_cancel", json!({"taskId":task})).await;
    assert!(
        matches!(
            result["status"].as_str(),
            Some("cancel_requested" | "cancelled")
        ),
        "{result}"
    );
    until_noticed(&mut signal, || {
        a.h.engine
            .store()
            .task(&task)
            .unwrap()
            .unwrap()
            .status
            .is_terminal()
    })
    .await;
    let record = a.h.engine.store().task(&task).unwrap().unwrap();
    assert_eq!(record.status, DelegationStatus::Cancelled, "{record:?}");
    let published = store.item(parent, &row.item_id).unwrap().unwrap();
    assert!(
        matches!(published.body,s1_protocol::item::ItemBody::Delegation{
        task_status:DelegationStatus::Cancelled,child_environment_id:Some(env),..
    } if env==b.id)
    );
    assert_eq!(
        record.completion_delivery,
        Some(s1_protocol::task::CompletionDelivery::Disposed)
    );
    assert_eq!(
        a.h.engine.store().queue_len(&a.h.thread.thread_id).unwrap(),
        0
    );
    assert!(
        b.h.engine
            .store()
            .runs(&child)
            .unwrap()
            .last()
            .unwrap()
            .ended_at
            .is_some()
    );
    assert!(
        b.h.engine
            .store()
            .runs(&b.h.thread.thread_id)
            .unwrap()
            .last()
            .unwrap()
            .ended_at
            .is_none()
    );
}

#[tokio::test]
async fn restarting_the_parent_resumes_remote_work_and_cancellation() {
    let other = Linked::new(PermissionMode::ApprovalRequired).await;
    let (other, dir, thread, task, child) = tokio::task::spawn_blocking(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let dir = tempfile::tempdir().unwrap();
            let store = Arc::new(Store::open(&dir.path().join("s1.db")).unwrap());
            let h = harness_in(store, dir, Duration::ZERO, PermissionMode::ApprovalRequired).await;
            make_live(&h, &h.thread);
            let parent = Linked::with_harness(h).await;
            parent.add(&other, Access::ApprovalRequired).await;
            let auth = token(&parent.h);
            let (task, child) = waiting_task(&parent, &other, &auth).await;
            parent.h.engine.close_connections().await;
            (other, parent.h._dir, parent.h.thread, task, child)
        })
    })
    .await
    .unwrap();
    let store = Arc::new(Store::open(&dir.path().join("s1.db")).unwrap());
    store.reconcile(now_ms()).unwrap();
    assert!(!store.task(&task).unwrap().unwrap().status.is_terminal());
    let engine = Engine::new(
        store.clone(),
        common::fake_launcher(Duration::ZERO),
        "restored",
    );
    engine.refresh_agents().await;
    let mut changes = engine.notices().subscribe();
    let endpoint = engine.start_mcp().await.unwrap();
    let resumed = Linked::with_harness(Harness {
        engine,
        endpoint,
        thread,
        _dir: dir,
    })
    .await;
    let result = call(
        &resumed.h,
        &token(&resumed.h),
        "task_cancel",
        json!({"taskId":task}),
    )
    .await;
    assert_ne!(result["status"], Value::Null, "{result}");
    until_noticed(&mut changes, || {
        store.task(&task).unwrap().unwrap().status.is_terminal()
    })
    .await;
    assert_eq!(
        store.task(&task).unwrap().unwrap().status,
        DelegationStatus::Cancelled
    );
    assert!(
        other
            .h
            .engine
            .store()
            .runs(&child)
            .unwrap()
            .last()
            .unwrap()
            .ended_at
            .is_some()
    );
}

#[tokio::test]
async fn a_remote_question_is_reported_to_the_parent_and_can_be_answered_on_its_source() {
    let a = Linked::with_harness(
        paced_harness(Duration::from_millis(500), PermissionMode::ApprovalRequired).await,
    )
    .await;
    start_parent_turn(&a.h).await;
    let b = Linked::new(PermissionMode::FullAccess).await;
    a.add(&b, Access::ApprovalRequired).await;
    let auth = token(&a.h);
    let result = call(
        &a.h,
        &auth,
        "delegate_task",
        json!({"task":"Ask which tests","mode":"wait","timeoutMs":3000,
        "target":{"environmentId":b.id,"projectId":b.h.thread.project_id,"model":"question"}}),
    )
    .await;
    assert_eq!(result["status"], "waiting", "{result}");
    assert_eq!(result["hasPendingQuestion"], true, "{result}");
    let list = call(
        &a.h,
        &auth,
        "s1_pending_request",
        json!({"environmentId":b.id,"action":"list","threadId":result["childThreadId"]}),
    )
    .await;
    let request = list["requestIds"][0]
        .as_str()
        .unwrap_or_else(|| panic!("{list}"));
    let read=call(&a.h,&auth,"s1_pending_request",json!({"environmentId":b.id,"action":"read","threadId":result["childThreadId"],"requestId":request})).await;
    let questions = read["questions"]
        .as_array()
        .unwrap_or_else(|| panic!("{read}"));
    let answers: serde_json::Map<String, Value> = questions
        .iter()
        .map(|q| (q["id"].as_str().unwrap().into(), json!(["Unicode"])))
        .collect();
    let mut notices = a.h.engine.notices().subscribe();
    let answered=call(&a.h,&auth,"s1_pending_request",json!({"environmentId":b.id,"action":"respond","threadId":result["childThreadId"],"requestId":request,"answers":answers})).await;
    assert!(answered["sequence"].is_number(), "{answered}");
    let id = s1_protocol::ids::TaskId::from_raw(result["taskId"].as_str().unwrap());
    until_noticed(&mut notices, || {
        a.h.engine
            .store()
            .task(&id)
            .unwrap()
            .unwrap()
            .status
            .is_terminal()
    })
    .await;
    let done = a.h.engine.store().task(&id).unwrap().unwrap();
    assert_eq!(done.status, DelegationStatus::Completed, "{done:?}");
    assert!(
        !a.h.engine
            .store()
            .queued(&a.h.thread.thread_id)
            .unwrap()
            .iter()
            .any(|entry| entry.text.contains(request))
    );
}

#[tokio::test]
async fn follow_up_messages_on_the_same_remote_child_get_one_new_task_per_run() {
    let parent = Linked::with_harness(
        paced_harness(Duration::from_millis(500), PermissionMode::FullAccess).await,
    )
    .await;
    start_parent_turn(&parent.h).await;
    let host = Linked::new(PermissionMode::FullAccess).await;
    parent.add(&host, Access::ApprovalRequired).await;
    let auth = token(&parent.h);
    let original=call(&parent.h,&auth,"delegate_task",json!({
        "mode":"wait","task":"Describe this test host","target":{"providerInstanceId":"fake","model":"profile","environmentId":host.id,"projectId":host.h.thread.project_id}
    })).await;
    assert_eq!(original["status"], "completed", "{original}");
    let args = json!({"threadId":original["childThreadId"],"environmentId":host.id,"message":"Which features are enabled?","clientRequestId":"once"});
    let first = call(&parent.h, &auth, "s1_thread_send", args.clone()).await;
    let id = first["taskId"]
        .as_str()
        .unwrap_or_else(|| panic!("{first}"));
    assert_ne!(id, original["taskId"]);
    let replay = call(&parent.h, &auth, "s1_thread_send", args).await;
    assert_eq!(replay["taskId"], id, "{replay}");
    let mut changes = parent.h.engine.notices().subscribe();
    let saved = s1_protocol::ids::TaskId::from_raw(id);
    until_noticed(&mut changes, || {
        parent
            .h
            .engine
            .store()
            .task(&saved)
            .unwrap()
            .unwrap()
            .status
            .is_terminal()
    })
    .await;
    let records = parent
        .h
        .engine
        .store()
        .tasks_for_parent(&parent.h.thread.thread_id)
        .unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(
        records[1].remote_child.as_ref().unwrap().run_id.as_str(),
        first["runId"]
    );
    assert_eq!(records[1].status, DelegationStatus::Completed);
}

#[tokio::test]
async fn a_read_only_link_relays_a_snapshot_and_its_tail_but_stops_on_revocation() {
    use s1_protocol::{
        ids::RequestId,
        item::{Item, ItemBody, ItemStatus},
        ops::{DeviceRevoke, DevicesList, PeerRead, ThreadSubscription},
        peer::{Failure, Query, ThreadRead, Window},
        remote::DeviceRef,
    };
    let source = Linked::new(PermissionMode::FullAccess).await;
    let host = Linked::new(PermissionMode::ApprovalRequired).await;
    source.add(&host, Access::ReadOnly).await;
    let target = &host.h.thread.thread_id;
    let store = host.h.engine.store();
    let turn = store.runs(target).unwrap().pop().unwrap().turn_id;
    let post = |text: &str| {
        let item = Item::new(
            turn.clone(),
            ItemStatus::Completed,
            ItemBody::AgentMsg { text: text.into() },
            now_ms(),
        );
        let event = s1_protocol::ThreadEvent::for_item(item.clone());
        let seq = store.append(target, &event, now_ms()).unwrap();
        host.h.engine.hub().publish_thread(target, seq, &event);
        item.item_id
    };
    let first = post("Before subscribing");
    let request = |query| ThreadRead {
        environment_id: host.id.clone(),
        thread_id: target.clone(),
        query,
        request_id: RequestId::new(),
    };
    let initial = source
        .rpc
        .request::<PeerRead>(&request(Query::Watch { after_seq: None }))
        .await
        .unwrap()
        .unwrap();
    let Window::Current {
        subscription:
            ThreadSubscription::Snapshot {
                snapshot_seq,
                items,
                ..
            },
        ..
    } = initial.window
    else {
        panic!("missing snapshot")
    };
    assert!(items.iter().any(|item| item.item_id == first));
    let second = post("After subscribing");
    let next = source
        .rpc
        .request::<PeerRead>(&request(Query::Watch {
            after_seq: Some(snapshot_seq),
        }))
        .await
        .unwrap()
        .unwrap();
    let Window::Current {
        subscription: ThreadSubscription::Catchup { .. },
        events,
    } = next.window
    else {
        panic!("missing replay")
    };
    assert_eq!(events.len(), 1);
    assert!(
        events[0]
            .1
            .item()
            .is_some_and(|item| item.item_id == second)
    );
    let earlier = source
        .rpc
        .request::<PeerRead>(&request(Query::Earlier {
            before_item: second,
        }))
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(earlier.window,Window::Earlier{page} if page.items.iter().any(|i|i.item_id==first))
    );
    let read = source
        .rpc
        .request::<PeerRead>(&request(Query::Item {
            item_id: first.clone(),
        }))
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(read.window,Window::Item{item} if item.item_id==first));
    let device = host
        .rpc
        .request::<DevicesList>(&Empty {})
        .await
        .unwrap()
        .pop()
        .unwrap();
    host.rpc
        .request::<DeviceRevoke>(&DeviceRef { id: device.id })
        .await
        .unwrap();
    let denied = source
        .rpc
        .request::<PeerRead>(&request(Query::Watch { after_seq: None }))
        .await
        .unwrap();
    assert!(matches!(denied, Err(Failure::Refused)), "{denied:?}");
}

#[path = "handoff.rs"]
mod handoff;

#[tokio::test]
async fn the_machine_id_can_address_the_current_host_without_a_loopback_link() {
    let node = Linked::new(PermissionMode::FullAccess).await;
    let auth = token(&node.h);
    let links = call(&node.h, &auth, "s1_environment_links", json!({})).await;
    let identity = call(&node.h, &auth, "s1_environment_read", json!({})).await;
    assert_eq!(identity["environmentId"], links["environmentId"]);
    assert_eq!(identity["environmentId"], node.id);
    assert_eq!(links["label"], node.h.engine.name());
    assert!(
        links["notListed"]
            .as_str()
            .unwrap()
            .contains("s1_environment_link")
    );
    for id in [&node.id, "local"] {
        let answer = call(
            &node.h,
            &auth,
            "s1_thread_read",
            json!({"environmentId":id,"threadId":node.h.thread.thread_id}),
        )
        .await;
        assert_eq!(
            answer["thread"]["threadId"],
            node.h.thread.thread_id.as_str(),
            "{answer}"
        );
        assert!(
            answer["thread"]["link"]
                .as_str()
                .is_some_and(|link| link.contains(&node.id)),
            "{answer}"
        );
    }
    let rejected = call(
        &node.h,
        &auth,
        "s1_environment_link",
        json!({"environmentId":node.id}),
    )
    .await;
    assert_eq!(rejected["code"], "invalid_request");
}
