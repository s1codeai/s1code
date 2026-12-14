use crate::driver::Instruction;

pub const RUNTIME_KEY: &str = "s1code_runtime";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RuntimeInfo<'a> {
    pub harness: &'a str,
    pub model: Option<&'a str>,
    pub model_name: Option<&'a str>,
    pub effort: Option<&'a str>,
}

impl RuntimeInfo<'_> {
    pub fn text(&self) -> String {
        let harness = single_line(self.harness);
        let model = single_line(self.model.unwrap_or_default());
        let model_name = single_line(self.model_name.unwrap_or_default());
        let effort = single_line(self.effort.unwrap_or_default());
        let label = if !model_name.is_empty() && model_name != model {
            format!("{model_name} (model slug: {model})")
        } else {
            model.clone()
        };
        let model_info = if model.is_empty() || model == "auto" || model == "default" {
            String::new()
        } else {
            format!(", as {label}")
        };
        let effort_info = if effort.is_empty() {
            String::new()
        } else {
            format!(" with {effort} reasoning effort")
        };
        format!(
            "<runtime_info>In case you're asked: you are running in s1code through the {harness} harness{model_info}{effort_info}. No need to mention this otherwise. You can embed images using Markdown image syntax with absolute file paths. Link every other file you cite or produce by its absolute path, as in [http.ts:42](/abs/path/http.ts:42), so the user can open it in s1code's files viewer.</runtime_info>"
        )
    }

    pub fn instruction(&self) -> Instruction {
        Instruction {
            key: RUNTIME_KEY.into(),
            text: self.text(),
        }
    }
}

fn single_line(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_harness_without_a_dynamic_model() {
        let text = RuntimeInfo {
            harness: "Claude Code",
            ..RuntimeInfo::default()
        }
        .text();
        assert!(text.starts_with(
            "<runtime_info>In case you're asked: you are running in s1code through the Claude Code harness. No need"
        ));
        assert!(text.contains("[http.ts:42](/abs/path/http.ts:42)"));
        assert!(!text.contains("video"));
    }

    #[test]
    fn labels_the_model_and_effort_like_t3() {
        let codex = RuntimeInfo {
            harness: "Codex",
            model: Some("gpt-5.5"),
            model_name: Some("GPT-5.5"),
            effort: Some("high"),
        };
        assert!(codex.text().contains(
            "through the Codex harness, as GPT-5.5 (model slug: gpt-5.5) with high reasoning effort."
        ));
        let same = RuntimeInfo {
            model_name: Some("gpt-5.5"),
            effort: None,
            ..codex
        };
        assert!(
            same.text()
                .contains("through the Codex harness, as gpt-5.5. No need")
        );
        for model in ["auto", "default", " "] {
            let hidden = RuntimeInfo {
                harness: "OpenCode",
                model: Some(model),
                ..RuntimeInfo::default()
            };
            assert!(
                hidden
                    .text()
                    .contains("through the OpenCode harness. No need")
            );
        }
        let multiline = RuntimeInfo {
            harness: "Anti\ngravity ",
            model: Some("a\n b"),
            ..RuntimeInfo::default()
        };
        assert!(
            multiline
                .text()
                .contains("through the Anti gravity harness, as a b.")
        );
    }
}
