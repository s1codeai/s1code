use super::*;
use std::sync::{Arc, Mutex, Weak};
use tokio::sync::OnceCell;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Status,
    Connect,
}

impl Operation {
    fn name(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Connect => "connect",
        }
    }
}

struct Token {
    value: String,
    issued: i64,
    expires: i64,
}

impl Token {
    fn valid(&self, now: i64) -> bool {
        now >= self.issued && self.expires > now.saturating_add(5_000)
    }
}

type Slot = Arc<OnceCell<Token>>;

#[derive(Clone, PartialEq, Eq)]
struct Owner {
    storage: Storage,
    generation: String,
    relay: String,
    thumbprint: String,
}

struct Entry {
    owner: Owner,
    operation: Operation,
    slot: Slot,
}

type Check = OnceCell<Result<Value, Failure>>;

struct Pending {
    owner: Owner,
    id: Uuid,
    result: Weak<Check>,
}

#[derive(Default)]
struct Cache {
    grants: Vec<Entry>,
    pending: Vec<Pending>,
}

impl Cache {
    fn slot(&mut self, owner: Owner, operation: Operation, now: i64) -> Slot {
        self.grants.retain(|entry| {
            (entry.owner.storage != owner.storage || entry.owner == owner)
                && entry.slot.get().is_none_or(|token| token.valid(now))
        });
        if let Some(entry) = self
            .grants
            .iter()
            .find(|entry| entry.owner == owner && entry.operation == operation)
        {
            return entry.slot.clone();
        }
        let slot = Arc::new(OnceCell::new());
        self.grants.push(Entry {
            owner,
            operation,
            slot: slot.clone(),
        });
        slot
    }

    fn checking(&mut self, owner: &Owner, id: Uuid) -> Arc<Check> {
        self.pending
            .retain(|check| check.result.strong_count() != 0);
        if let Some(shared) = self
            .pending
            .iter()
            .find(|check| check.id == id && &check.owner == owner)
            .and_then(|check| check.result.upgrade())
        {
            return shared;
        }
        let result = Arc::new(OnceCell::new());
        self.pending.push(Pending {
            owner: owner.clone(),
            id,
            result: Arc::downgrade(&result),
        });
        result
    }

    fn forget(&mut self, storage: &Storage) {
        self.pending.retain(|entry| &entry.owner.storage != storage);
        self.grants.retain(|entry| &entry.owner.storage != storage);
    }

    fn rejected(&mut self, slot: &Slot) {
        self.grants.retain(|entry| !Arc::ptr_eq(&entry.slot, slot));
    }
}

static CACHE: Mutex<Cache> = Mutex::new(Cache {
    grants: Vec::new(),
    pending: Vec::new(),
});

fn cache() -> std::sync::MutexGuard<'static, Cache> {
    CACHE.lock().unwrap_or_else(|error| error.into_inner())
}

pub(in crate::net::remote) fn forget(storage: &Storage) {
    cache().forget(storage);
}

fn rejected(status: u16, bytes: &[u8]) -> bool {
    status == 401
        && serde_json::from_slice::<Value>(bytes)
            .is_ok_and(|body| body["code"] == "auth_invalid" && body["reason"] == "invalid_bearer")
}

impl Account {
    async fn exchange_grant(&self, operation: Operation) -> Result<Token, Failure> {
        let issued = now();
        let relay = &self.config.relay;
        let url = format!("{relay}/v1/client/dpop-token");
        let client = if cfg!(target_arch = "wasm32") {
            "s1-web"
        } else {
            "s1-native"
        };
        let scope = format!("environment:{}", operation.name());
        let data = serde_urlencoded::to_string([
            ("grant_type", remote::EXCHANGE),
            ("subject_token", self.bearer()),
            ("subject_token_type", remote::ACCESS_TOKEN),
            ("requested_token_type", remote::ACCESS_TOKEN),
            ("resource", relay),
            ("scope", &scope),
            ("client_id", client),
        ])
        .map_err(|_| Failure::InvalidResponse)?;
        let proof = proof::sign("POST", &url, None).await?;
        let token: SessionToken = request(
            "POST",
            url,
            vec![
                (
                    "content-type".into(),
                    "application/x-www-form-urlencoded".into(),
                ),
                ("dpop".into(), proof),
            ],
            data.into_bytes(),
            HTTP_LIMIT,
        )
        .await?;
        if token.token_type != remote::TokenType::Dpop
            || token.issued_token_type != remote::ACCESS_TOKEN
            || token.scope != scope
            || token.access_token.is_empty()
            || token.expires_in <= 0
        {
            return Err(Failure::InvalidResponse);
        }
        Ok(Token {
            value: token.access_token,
            issued,
            expires: issued.saturating_add(token.expires_in.saturating_mul(1000)),
        })
    }

    async fn grant_owner(&self) -> Result<Owner, Failure> {
        Ok(Owner {
            storage: Storage::local()?,
            generation: self.generation.clone(),
            relay: self.config.relay.clone(),
            thumbprint: proof::thumbprint().await?,
        })
    }

    pub(super) async fn status_response(&self, id: &str) -> Result<Value, Failure> {
        let id = Uuid::parse_str(id).map_err(|_| Failure::InvalidLink)?;
        let owner = self.grant_owner().await?;
        let check = cache().checking(&owner, id);
        let answer = check
            .get_or_init(|| self.authorized(&owner, id, Operation::Status))
            .await;
        self.require_current().await?;
        answer.clone()
    }

    pub(super) async fn mint_response<T: serde::de::DeserializeOwned>(
        &self,
        id: &str,
    ) -> Result<T, Failure> {
        let id = Uuid::parse_str(id).map_err(|_| Failure::InvalidLink)?;
        let owner = self.grant_owner().await?;
        self.authorized(&owner, id, Operation::Connect).await
    }

    async fn authorized<T: serde::de::DeserializeOwned>(
        &self,
        owner: &Owner,
        id: Uuid,
        operation: Operation,
    ) -> Result<T, Failure> {
        let url = format!(
            "{}/v1/environments/{id}/{}",
            self.config.relay,
            operation.name()
        );
        let body = match operation {
            Operation::Connect => json_body(json!({"clientKeyThumbprint":owner.thumbprint}))?,
            Operation::Status => b"{}".to_vec(),
        };
        let mut refreshed = false;
        loop {
            self.require_current().await?;
            let slot = cache().slot(owner.clone(), operation, now());
            let token = slot
                .get_or_try_init(|| self.exchange_grant(operation))
                .await?;
            let proof = proof::sign("POST", &url, Some(&token.value)).await?;
            self.require_current().await?;
            let (status, data) = fetch(
                &http()?,
                "POST",
                url.clone(),
                vec![
                    ("dpop".into(), proof),
                    ("authorization".into(), format!("DPoP {}", token.value)),
                    ("content-type".into(), "application/json".into()),
                ],
                body.clone(),
                HTTP_LIMIT,
            )
            .await?;
            if rejected(status, &data) {
                cache().rejected(&slot);
                if !refreshed {
                    refreshed = true;
                    continue;
                }
            }
            return decode(status, &data);
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn owner(generation: &str) -> Owner {
        Owner {
            storage: Storage::at(std::path::Path::new("fixture")),
            generation: generation.into(),
            relay: "https://relay.invalid".into(),
            thumbprint: "device".into(),
        }
    }

    #[test]
    fn grants_are_shared_only_until_the_renewal_window_and_never_cross_devices_or_accounts() {
        let mut book = Cache::default();
        let first = book.slot(owner("a"), Operation::Status, 0);
        assert!(
            first
                .set(Token {
                    value: "short-lived".into(),
                    issued: 0,
                    expires: 10_000
                })
                .is_ok()
        );
        assert!(Arc::ptr_eq(
            &first,
            &book.slot(owner("a"), Operation::Status, 4999)
        ));
        let connect = book.slot(owner("a"), Operation::Connect, 4999);
        assert!(!Arc::ptr_eq(&first, &connect));
        let next = book.slot(owner("a"), Operation::Status, 5000);
        assert!(!Arc::ptr_eq(&first, &next));
        book.rejected(&first);
        assert!(Arc::ptr_eq(
            &next,
            &book.slot(owner("a"), Operation::Status, 5001)
        ));
        let other = book.slot(owner("b"), Operation::Status, 5001);
        assert!(!Arc::ptr_eq(&next, &other));
        assert!(!Arc::ptr_eq(
            &other,
            &book.slot(
                Owner {
                    thumbprint: "different".into(),
                    ..owner("b")
                },
                Operation::Status,
                5001
            )
        ));
        let dev = book.slot(
            Owner {
                relay: "https://dev.invalid".into(),
                ..owner("b")
            },
            Operation::Status,
            5001,
        );
        book.forget(&owner("b").storage);
        assert!(
            dev.set(Token {
                value: "stale".into(),
                issued: 5002,
                expires: 60000
            })
            .is_ok()
        );
        let current = book.slot(
            Owner {
                relay: "https://dev.invalid".into(),
                ..owner("b")
            },
            Operation::Status,
            5003,
        );
        assert!(current.get().is_none());
    }

    #[test]
    fn checks_share_only_pending_work_for_the_same_machine_and_login() {
        let mut cache = Cache::default();
        let id = Uuid::from_u128(1);
        let first = cache.checking(&owner("generation"), id);
        let same = cache.checking(&owner("generation"), id);
        assert!(Arc::ptr_eq(&first, &same));
        assert!(!Arc::ptr_eq(&first, &cache.checking(&owner("other"), id)));
        assert!(!Arc::ptr_eq(
            &first,
            &cache.checking(&owner("generation"), Uuid::from_u128(2))
        ));
        let old = Arc::downgrade(&first);
        drop(first);
        drop(same);
        assert!(old.upgrade().is_none());
        let next = cache.checking(&owner("generation"), id);
        cache.forget(&owner("generation").storage);
        assert!(!Arc::ptr_eq(
            &next,
            &cache.checking(&owner("generation"), id)
        ));
    }

    #[test]
    fn only_an_explicit_bearer_rejection_allows_another_exchange() {
        let invalid = br#"{"code":"auth_invalid","reason":"invalid_bearer"}"#;
        assert!(rejected(401, invalid));
        assert!(!rejected(403, invalid));
        assert!(!rejected(
            401,
            br#"{"code":"auth_invalid","reason":"invalid_dpop","dpopFailureReason":"time_window"}"#
        ));
        assert!(!rejected(401, b"proxy error"));
    }
}
