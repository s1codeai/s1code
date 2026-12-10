use std::fs::DirBuilder;
use std::io;
use std::path::Path;

use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use uuid::Uuid;

use crate::atomic_file::read_or_create;

pub struct Identity {
    pub id: Uuid,
    key: Ed25519KeyPair,
}

impl Identity {
    pub fn load(home: &Path) -> io::Result<Self> {
        let raw = read_or_create(&home.join("environment-id"), || {
            Ok(Uuid::new_v4().to_string().into_bytes())
        })?;
        let id = std::str::from_utf8(&raw)
            .ok()
            .and_then(|text| Uuid::parse_str(text.trim()).ok())
            .ok_or(io::ErrorKind::InvalidData)?;
        let secrets = home.join("secrets");
        let mut builder = DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&secrets)?;
        let der = read_or_create(&secrets.join("environment-ed25519.pk8"), || {
            Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
                .map(|key| key.as_ref().to_vec())
                .map_err(|_| io::Error::other("signing_key_generation_failed"))
        })?;
        let key = Ed25519KeyPair::from_pkcs8(&der).map_err(|_| io::ErrorKind::InvalidData)?;
        Ok(Self { id, key })
    }

    pub fn sign(&self, challenge: &[u8]) -> Vec<u8> {
        self.key.sign(challenge).as_ref().to_vec()
    }
    pub fn public_key(&self) -> &[u8] {
        self.key.public_key().as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persisted_identity_verifies_a_challenge_across_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let first = Identity::load(dir.path()).unwrap();
        let next = Identity::load(dir.path()).unwrap();
        assert_eq!(first.id, next.id);
        let key =
            ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, next.public_key());
        key.verify(b"challenge", &first.sign(b"challenge")).unwrap();
        assert!(key.verify(b"different", &first.sign(b"challenge")).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                dir.path()
                    .join("secrets/environment-ed25519.pk8")
                    .metadata()
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
    }
}
