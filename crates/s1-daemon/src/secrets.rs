use std::collections::{BTreeMap, HashMap};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use hmac::{Hmac, Mac};
use s1_protocol::ids::{ItemId, ThreadId};
use s1_protocol::item::{SecretField, SecretStatus};
use sha2::Sha256;
use tokio::sync::watch;

use crate::engine::configured_home;
use crate::sync::LockExt;

pub const REF_PREFIX: &str = "secret-ref:";
const TTL: Duration = Duration::from_secs(24 * 60 * 60);
const NAME_HEX: usize = 32;

type HmacSha256 = Hmac<Sha256>;

s1_protocol::string_enum! {
    pub enum SecretFailure {
        StoreFailed => "store_failed",
        RefUnavailable => "ref_unavailable",
        ConsumeFailed => "consume_failed",
        NotAFileRequest => "not_a_file_request",
    }
}

impl SecretFailure {
    pub fn message(self) -> &'static str {
        match self {
            Self::StoreFailed => "Could not store the secret.",
            Self::RefUnavailable => {
                "That secretRef was already used or does not exist. Ask the user again with request_secret."
            }
            Self::ConsumeFailed => "Could not use that secretRef. Try again.",
            Self::NotAFileRequest => {
                "The user did not save this secret for shell use. Ask again with request_secret and delivery: \"file\"."
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Delivered {
    File(PathBuf),
    Files(BTreeMap<String, PathBuf>),
}

struct Stored {
    value: String,
    saved_at: SystemTime,
}

struct Card {
    status: watch::Sender<SecretStatus>,
    opened_at: SystemTime,
}

#[derive(Default)]
struct State {
    cards: HashMap<ItemId, Card>,
    values: HashMap<String, Stored>,
}

#[derive(Default)]
pub struct Secrets {
    home: Mutex<PathBuf>,
    key: OnceLock<[u8; 32]>,
    state: Mutex<State>,
    files: Mutex<()>,
}

impl Secrets {
    pub fn set_home(&self, home: PathBuf) {
        *self.home.locked() = home;
        self.sweep();
    }

    fn files_dir(&self) -> Option<PathBuf> {
        let home = self.home.locked().clone();
        configured_home(&home).map(|home| home.join("secrets").join("files"))
    }

    fn name(&self, parts: &[&str]) -> String {
        let key = self.key.get_or_init(|| {
            let mut key = [0u8; 32];
            getrandom::fill(&mut key).expect("system randomness unavailable");
            key
        });
        let mut mac = HmacSha256::new_from_slice(key).expect("hmac accepts any key length");
        mac.update(parts.join("\0").as_bytes());
        let tag = mac.finalize().into_bytes();
        tag.iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()[..NAME_HEX]
            .to_owned()
    }

    pub fn card_id(&self, thread: &ThreadId, key: &str) -> ItemId {
        ItemId::from_raw(format!("itm_secret_{}", self.name(&[thread.as_str(), key])))
    }

    fn value_name(&self, thread: &ThreadId, item: &ItemId, field: Option<&str>) -> String {
        match field {
            Some(field) => self.name(&[thread.as_str(), item.as_str(), field]),
            None => self.name(&[thread.as_str(), item.as_str()]),
        }
    }

    pub fn open(&self, item: &ItemId) -> watch::Receiver<SecretStatus> {
        self.sweep();
        let mut state = self.state.locked();
        state
            .cards
            .entry(item.clone())
            .or_insert_with(|| Card {
                status: watch::channel(SecretStatus::Pending).0,
                opened_at: SystemTime::now(),
            })
            .status
            .subscribe()
    }

    pub fn status(&self, item: &ItemId) -> Option<SecretStatus> {
        self.state
            .locked()
            .cards
            .get(item)
            .map(|card| *card.status.borrow())
    }

    pub fn settle(&self, item: &ItemId, status: SecretStatus) {
        if let Some(card) = self.state.locked().cards.get(item) {
            card.status.send_replace(status);
        }
    }

    pub fn save(&self, thread: &ThreadId, item: &ItemId, values: &[(Option<&str>, &str)]) {
        let names: Vec<_> = values
            .iter()
            .map(|(field, _)| self.value_name(thread, item, *field))
            .collect();
        let mut state = self.state.locked();
        for (name, (_, value)) in names.into_iter().zip(values) {
            state.values.insert(
                name,
                Stored {
                    value: (*value).to_owned(),
                    saved_at: SystemTime::now(),
                },
            );
        }
    }

    pub fn saved_ref(&self, thread: &ThreadId, item: &ItemId) -> Option<String> {
        let name = self.value_name(thread, item, None);
        self.state
            .locked()
            .values
            .contains_key(&name)
            .then(|| format!("{REF_PREFIX}{name}"))
    }

    pub fn deliver(
        &self,
        thread: &ThreadId,
        item: &ItemId,
        fields: Option<&[SecretField]>,
    ) -> Result<Delivered, SecretFailure> {
        let dir = self.files_dir().ok_or(SecretFailure::StoreFailed)?;
        let _files = self.files.locked();
        let Some(fields) = fields else {
            let name = self.value_name(thread, item, None);
            return self.deliver_one(&dir, &name).map(Delivered::File);
        };
        let mut files = BTreeMap::new();
        for field in fields {
            let name = self.value_name(thread, item, Some(&field.name));
            match self.deliver_one(&dir, &name) {
                Ok(file) => {
                    files.insert(field.name.clone(), file);
                }
                Err(SecretFailure::RefUnavailable) if field.optional == Some(true) => {}
                Err(failure) => return Err(failure),
            }
        }
        Ok(Delivered::Files(files))
    }

    fn deliver_one(&self, dir: &Path, name: &str) -> Result<PathBuf, SecretFailure> {
        let file = dir.join(name);
        if file.exists() {
            self.state.locked().values.remove(name);
            return Ok(file);
        }
        let value = {
            let state = self.state.locked();
            let stored = state
                .values
                .get(name)
                .ok_or(SecretFailure::RefUnavailable)?;
            stored.value.clone()
        };
        write_secret_file(dir, &file, &value)?;
        self.state.locked().values.remove(name);
        Ok(file)
    }

    pub fn save_pasted(
        &self,
        thread: &ThreadId,
        namespace: &str,
        key: &str,
        value: &str,
    ) -> Result<PathBuf, SecretFailure> {
        self.sweep();
        let dir = self.files_dir().ok_or(SecretFailure::StoreFailed)?;
        let name = self.name(&[thread.as_str(), "pasted", namespace, key]);
        let file = dir.join(name);
        let _files = self.files.locked();
        if !file.exists() {
            write_secret_file(&dir, &file, value)?;
        }
        Ok(file)
    }

    pub fn discard(&self, thread: &ThreadId, item: &ItemId, fields: Option<&[SecretField]>) {
        let names: Vec<_> = match fields {
            Some(fields) => fields
                .iter()
                .map(|field| self.value_name(thread, item, Some(&field.name)))
                .collect(),
            None => vec![self.value_name(thread, item, None)],
        };
        let mut state = self.state.locked();
        for name in names {
            state.values.remove(&name);
        }
    }

    fn sweep(&self) {
        let now = SystemTime::now();
        let expired = |at: SystemTime| now.duration_since(at).is_ok_and(|age| age > TTL);
        {
            let mut state = self.state.locked();
            state.values.retain(|_, stored| !expired(stored.saved_at));
            state.cards.retain(|_, card| {
                !expired(card.opened_at) || *card.status.borrow() == SecretStatus::Pending
            });
        }
        let Some(dir) = self.files_dir() else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let stem = name.strip_suffix(".partial").unwrap_or(name);
            if stem.len() != NAME_HEX || !stem.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                continue;
            }
            let old = entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .is_ok_and(expired);
            if old && let Err(error) = std::fs::remove_file(entry.path()) {
                tracing::warn!(%error, "could not delete an expired secret file");
            }
        }
    }
}

fn write_secret_file(dir: &Path, file: &Path, value: &str) -> Result<(), SecretFailure> {
    let partial = file.with_extension("partial");
    let written = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
        match std::fs::remove_file(&partial) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(&partial)?.write_all(value.as_bytes())?;
        std::fs::rename(&partial, file)
    })();
    written.map_err(|error| {
        tracing::warn!(%error, "could not write a secret file");
        SecretFailure::StoreFailed
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secrets() -> (Secrets, tempfile::TempDir) {
        let home = tempfile::tempdir().unwrap();
        let secrets = Secrets::default();
        secrets.set_home(home.path().to_owned());
        (secrets, home)
    }

    #[test]
    fn a_saved_value_moves_to_one_owner_only_file_once() {
        let (secrets, _home) = secrets();
        let thread = ThreadId::new();
        let item = secrets.card_id(&thread, "run:key");
        assert_eq!(item, secrets.card_id(&thread, "run:key"));
        secrets.save(&thread, &item, &[(None, "hunter2 ")]);
        let reference = secrets.saved_ref(&thread, &item).unwrap();
        assert!(reference.starts_with(REF_PREFIX));
        assert_eq!(reference.len(), REF_PREFIX.len() + NAME_HEX);
        let Delivered::File(file) = secrets.deliver(&thread, &item, None).unwrap() else {
            panic!("a request without fields delivers one file");
        };
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "hunter2 ");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
            let dir = std::fs::metadata(file.parent().unwrap()).unwrap();
            assert_eq!(dir.permissions().mode() & 0o777, 0o700);
        }
        assert_eq!(secrets.saved_ref(&thread, &item), None);
        assert_eq!(
            secrets.deliver(&thread, &item, None),
            Ok(Delivered::File(file))
        );
    }

    #[test]
    fn optional_fields_left_empty_are_missing_from_files() {
        let (secrets, _home) = secrets();
        let thread = ThreadId::new();
        let item = secrets.card_id(&thread, "k");
        let field = |name: &str, optional| SecretField {
            name: name.into(),
            label: name.into(),
            placeholder: None,
            secret: None,
            optional,
        };
        let fields = [field("email", None), field("otp", Some(true))];
        secrets.save(&thread, &item, &[(Some("email"), "me@example.com")]);
        let Delivered::Files(files) = secrets.deliver(&thread, &item, Some(&fields)).unwrap()
        else {
            panic!("a request with fields delivers files by name");
        };
        assert_eq!(files.keys().collect::<Vec<_>>(), ["email"]);
        let required = [field("email", None), field("password", None)];
        let other = secrets.card_id(&thread, "other");
        secrets.save(&thread, &other, &[(Some("email"), "me@example.com")]);
        assert_eq!(
            secrets.deliver(&thread, &other, Some(&required)),
            Err(SecretFailure::RefUnavailable)
        );
    }

    #[test]
    fn a_pasted_value_keeps_its_first_file_on_retry() {
        let (secrets, _home) = secrets();
        let thread = ThreadId::new();
        let first = secrets
            .save_pasted(&thread, "session", "key", "one")
            .unwrap();
        let again = secrets
            .save_pasted(&thread, "session", "key", "two")
            .unwrap();
        assert_eq!(first, again);
        assert_eq!(std::fs::read_to_string(&again).unwrap(), "one");
        let other = secrets.save_pasted(&thread, "other", "key", "two").unwrap();
        assert_ne!(first, other);
    }

    #[test]
    fn without_a_home_nothing_is_written() {
        let secrets = Secrets::default();
        let thread = ThreadId::new();
        assert_eq!(
            secrets.save_pasted(&thread, "s", "k", "v"),
            Err(SecretFailure::StoreFailed)
        );
    }
}
