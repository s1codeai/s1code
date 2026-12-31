use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectTransport {
    pub relay: String,
    pub account_generation: String,
}

impl ConnectTransport {
    pub fn belongs_to(&self, relay: &str, generation: &str) -> bool {
        self.relay == relay && self.account_generation == generation
    }
}
