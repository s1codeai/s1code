use std::collections::HashSet;
use std::num::NonZeroU32;
use std::sync::{LazyLock, Mutex};

type Target = (String, String, String, NonZeroU32);

static IN_FLIGHT: LazyLock<Mutex<HashSet<Target>>> = LazyLock::new(Mutex::default);

pub struct MergeFlight(Target);

impl MergeFlight {
    pub fn start(env: &str, host: &str, repository: &str, number: NonZeroU32) -> Option<Self> {
        let target = (
            env.to_owned(),
            host.to_ascii_lowercase(),
            repository.to_ascii_lowercase(),
            number,
        );
        let mut active = IN_FLIGHT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        active.insert(target.clone()).then(|| Self(target))
    }
}

impl Drop for MergeFlight {
    fn drop(&mut self) {
        IN_FLIGHT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_share_a_reservation_and_dropping_it_releases_the_target() {
        let number = NonZeroU32::MIN;
        let held = MergeFlight::start("local", "github.com", "owner/repo", number).unwrap();
        assert!(MergeFlight::start("local", "GitHub.com", "Owner/Repo", number).is_none());
        assert!(MergeFlight::start("remote", "github.com", "owner/repo", number).is_some());
        drop(held);
        assert!(MergeFlight::start("local", "github.com", "owner/repo", number).is_some());
    }
}
