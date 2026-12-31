use std::path::Path;

use s1_provider::SessionConfig;
use s1_provider::shell_env::inherited;

pub fn config(work: &Path, logs: &Path, groups: &Path, resume: Option<&str>) -> SessionConfig {
    let mut env = inherited();
    env.insert("FAKE_CLAUDE_LOG".into(), logs.display().to_string());
    env.insert("FAKE_CLAUDE_LIFELINE".into(), groups.display().to_string());
    env.insert("CLAUDECODE".into(), "1".into());
    env.remove("MCP_CONNECTION_NONBLOCKING");
    SessionConfig {
        env,
        resume: resume.map(str::to_owned),
        title: Some("Fake thread".into()),
        ..SessionConfig::new(
            "thread-1",
            work,
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/support/fake_cli.py")
                .display()
                .to_string(),
        )
    }
}
