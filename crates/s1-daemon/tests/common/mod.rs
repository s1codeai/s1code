use std::sync::Arc;
use std::time::Duration;

use s1_daemon::agent::launcher::Launcher;
use s1_protocol::model::AgentKind;
use s1_provider::fake::FakeProvider;
use s1_provider::{AgentRegistry, AgentSpec, Env};

pub fn fake_launcher(pace: Duration) -> Arc<Launcher> {
    Arc::new(
        Launcher::new(
            AgentRegistry::empty().with(AgentSpec::new("fake", "Fake", AgentKind::Fake, "fake")),
            Env::new(),
        )
        .with_provider(AgentKind::Fake, Arc::new(FakeProvider::new(pace))),
    )
}
