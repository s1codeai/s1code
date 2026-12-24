use std::collections::{BTreeMap, HashMap, HashSet};

use s1_protocol::permission::Decision;
use s1_provider::{DriverEvent, EventSink};
use serde_json::{Value, json};

use crate::forms;
use crate::http::Client;
use crate::normalize::parse_permission;
use crate::policy::{Policy, rule};
use crate::recovery::Pending;

#[derive(Default)]
pub(crate) struct Approvals {
    permissions: HashMap<String, Value>,
    forms: HashMap<String, Value>,
}

pub(crate) enum Kept {
    Permission(Value),
    Form(Value),
}

fn asked_by(request: &Value, sessions: &HashSet<String>) -> bool {
    request["sessionID"]
        .as_str()
        .is_some_and(|id| sessions.contains(id))
}

impl Approvals {
    pub fn show(&mut self, events: &EventSink, data: &Value) {
        if let Some(request) = parse_permission(data)
            && !self.permissions.contains_key(&request.request_key)
        {
            self.permissions
                .insert(request.request_key.clone(), data.clone());
            events.approval(request);
        }
    }

    pub async fn ask(&mut self, client: &Client, events: &EventSink, form: &Value) {
        if !self.show_form(events, form) {
            forms::cancel(client, form, Some(forms::UNSHOWN)).await;
        }
    }

    fn show_form(&mut self, events: &EventSink, form: &Value) -> bool {
        let Some(id) = form["id"].as_str() else {
            return true;
        };
        if self.forms.contains_key(id) {
            return true;
        }
        let Some(questions) = forms::questions(form) else {
            return false;
        };
        self.forms.insert(id.to_owned(), form.clone());
        events.emit(DriverEvent::Question {
            request_key: id.to_owned(),
            tool_key: form["metadata"]["tool"]["id"].as_str().map(str::to_owned),
            questions,
        });
        true
    }

    pub fn granted(&self, policy: &Policy) -> Vec<Value> {
        self.permissions
            .values()
            .filter(|request| policy.granted(request))
            .cloned()
            .collect()
    }

    pub fn take(&mut self, request_key: &str) -> Option<Value> {
        self.permissions.remove(request_key)
    }

    pub async fn answer_form(
        &mut self,
        client: &Client,
        request_key: &str,
        answers: &BTreeMap<String, Vec<String>>,
    ) {
        let Some(form) = self.forms.remove(request_key) else {
            return;
        };
        let answer = forms::answer(&form, answers);
        let answered = answer.values().any(|value| match value {
            Value::Array(values) => !values.is_empty(),
            _ => true,
        });
        if answered {
            forms::reply(client, &form, answer).await;
        } else {
            forms::cancel(client, &form, Some(forms::SKIPPED)).await;
        }
    }

    pub fn replied(&mut self, events: &EventSink, request_key: &str) {
        if self.permissions.remove(request_key).is_some() {
            events.approval_withdrawn(request_key);
        }
    }

    pub fn settled(&mut self, events: &EventSink, form_id: &str) {
        if self.forms.remove(form_id).is_some() {
            events.emit(DriverEvent::QuestionWithdrawn {
                request_key: form_id.to_owned(),
            });
        }
    }

    pub fn withdraw(&mut self, events: &EventSink, children: &HashSet<String>) -> Vec<Kept> {
        let mut kept: Vec<Kept> = self
            .permissions
            .drain()
            .filter_map(|(key, request)| {
                events.approval_withdrawn(key);
                asked_by(&request, children).then_some(Kept::Permission(request))
            })
            .collect();
        for (request_key, form) in self.forms.drain() {
            events.emit(DriverEvent::QuestionWithdrawn { request_key });
            if asked_by(&form, children) {
                kept.push(Kept::Form(form));
            }
        }
        kept
    }

    pub fn show_again(&mut self, events: &EventSink, kept: Vec<Kept>) {
        for request in kept {
            match request {
                Kept::Permission(request) => self.show(events, &request),
                Kept::Form(form) => {
                    self.show_form(events, &form);
                }
            }
        }
    }

    pub async fn recover_children(
        &mut self,
        client: &Client,
        events: &EventSink,
        children: &HashSet<String>,
    ) -> std::io::Result<()> {
        self.permissions.retain(|key, request| {
            let keep = asked_by(request, children);
            if !keep {
                events.approval_withdrawn(key);
            }
            keep
        });
        self.forms.retain(|key, form| {
            let keep = asked_by(form, children);
            if !keep {
                events.emit(DriverEvent::QuestionWithdrawn {
                    request_key: key.clone(),
                });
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
        for (request_key, request) in self.permissions.drain() {
            let asker = request["sessionID"].as_str().unwrap_or(root);
            reply(client, asker, &request_key, json!({"decision": "reject"})).await;
            events.approval_withdrawn(request_key);
        }
        for (request_key, form) in self.forms.drain() {
            forms::cancel(client, &form, None).await;
            events.emit(DriverEvent::QuestionWithdrawn { request_key });
        }
    }

    pub async fn restore(
        &mut self,
        client: &Client,
        events: &EventSink,
        asker: &str,
        pending: &Pending,
    ) {
        self.permissions.retain(|key, request| {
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
        self.forms.retain(|key, form| {
            let still_asked = pending
                .forms
                .iter()
                .any(|entry| entry["id"] == key.as_str());
            if form["sessionID"] == asker && !still_asked {
                events.emit(DriverEvent::QuestionWithdrawn {
                    request_key: key.clone(),
                });
                false
            } else {
                true
            }
        });
        for request in &pending.permissions {
            self.show(events, request);
        }
        for form in &pending.forms {
            self.ask(client, events, form).await;
        }
    }
}

async fn reply(client: &Client, session: &str, key: &str, body: Value) {
    let _ = client
        .post_json(
            &format!("/api/session/{session}/permission/{key}/reply"),
            body,
        )
        .await;
}

pub(crate) async fn allow_once(client: &Client, request: &Value) {
    if let (Some(session), Some(key)) = (request["sessionID"].as_str(), request["id"].as_str()) {
        reply(client, session, key, json!({"decision": "once"})).await;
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
    if decision == Decision::Deny {
        explain_decline(client, session, action, request).await;
        let declined = json!({"decision": "reject", "message": "The user declined this request."});
        reply(client, session, key, declined).await;
    } else {
        allow_once(client, request).await;
    }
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
