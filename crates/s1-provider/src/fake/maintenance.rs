use crate::{Env, LaunchCommand};

pub const CURRENT: &str = "1.0.0";
pub const LATEST: &str = "1.1.0";

pub fn update(env: Env) -> LaunchCommand {
    LaunchCommand {
        program: "/bin/sh".into(),
        args: [
            "-c",
            "printf '%s\\n' 'fake-agent'; exit \"${S1_FAKE_AGENT_UPDATE_EXIT_CODE:-0}\"",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
        env,
    }
}
