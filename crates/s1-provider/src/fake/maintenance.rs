use crate::{Env, LaunchCommand};

pub const CURRENT: &str = "1.0.0";
pub const LATEST: &str = "1.1.0";

pub fn update(env: Env) -> LaunchCommand {
    #[cfg(unix)]
    let (program, args) = (
        "/bin/sh",
        [
            "-c",
            "printf '%s\\n' 'fake-agent'; exit \"${S1_FAKE_AGENT_UPDATE_EXIT_CODE:-0}\"",
        ],
    );
    #[cfg(windows)]
    let (program, args) = (
        "cmd.exe",
        [
            "/C",
            "echo fake-agent & if defined S1_FAKE_AGENT_UPDATE_EXIT_CODE (exit /b %S1_FAKE_AGENT_UPDATE_EXIT_CODE%) else (exit /b 0)",
        ],
    );
    LaunchCommand {
        program: program.into(),
        args: args.into_iter().map(str::to_owned).collect(),
        env,
    }
}
