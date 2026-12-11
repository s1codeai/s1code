use std::collections::{HashMap, HashSet};

use s1_protocol::permission::Decision;
use s1_provider::EventSink;
use serde_json::{Value, json};

use crate::http::Client;
use crate::normalize::parse_permission;
use crate::policy::{Policy, rule};
use crate::recovery::Pending;

#[derive(Default)]
pub(crate) struct Approvals(HashMap<String, Value>);

impl Approvals {
    pub fn show(&mut self, events: &EventSink, data: &Value) {
        if let Some(request) = parse_permission(data)
            && !self.0.contains_key(&request.request_key)
        {
            self.0.insert(request.request_key.clone(), data.clone());
            events.approval(request);
        }
    }

    pub fn take(&mut self, request_key: &str) -> Option<Value> {
        self.0.remove(request_key)
    }

    pub fn replied(&mut self, events: &EventSink, request_key: &str) {
        if self.0.remove(request_key).is_some() {
            events.approval_withdrawn(request_key);
        }
    }

    pub fn withdraw(&mut self, events: &EventSink, children: &HashSet<String>) -> Vec<Value> {
        self.0
            .drain()
            .filter_map(|(key, request)| {
                events.approval_withdrawn(key);
                request["sessionID"]
                    .as_str()
                    .is_some_and(|id| children.contains(id))
                    .then_some(request)
            })
            .collect()
    }

    pub async fn recover_children(
        &mut self,
        client: &Client,
        events: &EventSink,
        children: &HashSet<String>,
    ) -> std::io::Result<()> {
        self.0.retain(|key, request| {
            let keep = request["sessionID"]
                .as_str()
                .is_some_and(|id| children.contains(id));
            if !keep {
                events.approval_withdrawn(key);
            }
            keep
        });
        for child in children {
            let pending = Pending::read(client, child).await?;
            self.restore(client, events, child, &pending).await;
        }
        Ok(())
    }

    pub async fn reject(&mut self, client: &Client, events: &EventSink, root: &str) {
        for (request_key, request) in self.0.drain() {
            let asker = request["sessionID"].as_str().unwrap_or(root);
            let _ = client
                .post_json(
                    &format!("/api/session/{asker}/permission/{request_key}/reply"),
                    json!({"decision": "reject"}),
                )
                .await;
            events.approval_withdrawn(request_key);
        }
    }

    pub async fn restore(
        &mut self,
        client: &Client,
        events: &EventSink,
        asker: &str,
        pending: &Pending,
    ) {
        self.0.retain(|key, request| {
            let still_asked = pending
                .permissions
                .iter()
                .any(|entry| entry["id"] == key.as_str());
            if request["sessionID"] == asker && !still_asked {
                events.approval_withdrawn(key.clone());
                false
            } else {
                true
            }
        });
        for request in &pending.permissions {
            self.show(events, request);
        }
        for form in &pending.forms {
            cancel_form(client, form).await;
        }
    }
}

pub(crate) async fn answer_permission(
    client: &Client,
    policy: &mut Policy,
    key: &str,
    request: &Value,
    decision: Decision,
) {
    let Some(session) = request["sessionID"].as_str() else {
        return;
    };
    let action = request["action"].as_str().unwrap_or_default();
    if decision == Decision::AllowSession {
        let grants = policy.session_grants(session);
        for pattern in request["save"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let grant = rule(action, pattern, "allow");
            if !grants.contains(&grant) {
                grants.push(grant);
            }
        }
        let _ = policy.write_rules(client, session).await;
    }
    let body = if decision == Decision::Deny {
        explain_decline(client, session, action, request).await;
        json!({"decision": "reject", "message": "The user declined this request."})
    } else {
        json!({"decision": "once"})
    };
    let _ = client
        .post_json(
            &format!("/api/session/{session}/permission/{key}/reply"),
            body,
        )
        .await;
}

async fn explain_decline(client: &Client, session: &str, action: &str, request: &Value) {
    let resources = request["resources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let target = if resources.is_empty() {
        String::new()
    } else {
        format!(" ({resources})")
    };
    let _ = client.post_json(
        &format!("/api/session/{session}/synthetic"),
        json!({
            "text": format!("The user declined the {action} request{target}. Do not retry it; continue without it or ask the user how to proceed."),
            "delivery": "steer",
            "resume": false
        }),
    ).await;
}

pub(crate) async fn cancel_form(client: &Client, form: &Value) {
    if let (Some(asker), Some(id)) = (form["sessionID"].as_str(), form["id"].as_str()) {
        let _ = client.request(
            http::Method::DELETE,
            &format!("/api/session/{asker}/form/{id}"),
            Some(json!({"message": "This client cannot display the question. Continue without an answer."})),
        ).await;
    }
}
