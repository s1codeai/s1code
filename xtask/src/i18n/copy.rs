use std::sync::LazyLock;

use fancy_regex::Regex;

struct Rule {
    locales: &'static [&'static str],
    pattern: &'static str,
    fix: &'static str,
}

const EVERY: &[&str] = &["en", "zh-CN"];
const ENGLISH: &[&str] = &["en"];
const CHINESE: &[&str] = &["zh-CN"];

const RULES: &[Rule] = &[
    Rule {
        locales: EVERY,
        pattern: r"\.\.\.",
        fix: "write `…`, not three dots",
    },
    Rule {
        locales: EVERY,
        pattern: r"[!！]",
        fix: "state it plainly, without an exclamation mark",
    },
    Rule {
        locales: ENGLISH,
        pattern: r#"""#,
        fix: "quote a name as “name”",
    },
    Rule {
        locales: ENGLISH,
        pattern: r"\w'\w|s' ",
        fix: "write the apostrophe as `’`",
    },
    Rule {
        locales: ENGLISH,
        pattern: r"(?i)(?<!review )\bthreads?\b",
        fix: "the interface says “chat”. Only GitHub has a “review thread”",
    },
    Rule {
        locales: ENGLISH,
        pattern: r"(?i)\bsettled?\b",
        fix: "“done” is the only word for a finished chat",
    },
    Rule {
        locales: CHINESE,
        pattern: r#"["“”]"#,
        fix: "quote a name as 「name」",
    },
    Rule {
        locales: CHINESE,
        pattern: r"[\x{4e00}-\x{9fff}][A-Za-z0-9]|[A-Za-z0-9][\x{4e00}-\x{9fff}]",
        fix: "put a space between Chinese and Latin letters or digits",
    },
    Rule {
        locales: CHINESE,
        pattern: r"[\x{4e00}-\x{9fff}](?:[,;:?(]|\.(?:\s|$))|\)[\x{4e00}-\x{9fff}]",
        fix: "use full-width punctuation after Chinese",
    },
    Rule {
        locales: CHINESE,
        pattern: r"线程|守护进程",
        fix: "say 对话 for a chat and 后台服务 for the daemon",
    },
    Rule {
        locales: CHINESE,
        pattern: r"(?i)\bagents?\b(?! Platform)",
        fix: "say 智能体. Only a product name keeps “Agent”",
    },
];

static PATTERNS: LazyLock<Vec<(&Rule, Regex)>> = LazyLock::new(|| {
    RULES
        .iter()
        .map(|rule| (rule, Regex::new(rule.pattern).expect("copy pattern")))
        .collect()
});
static PLACEHOLDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"%\{\w+\}").expect("placeholder pattern"));

pub fn check(locale: &str, text: &str) -> Vec<&'static str> {
    let text = PLACEHOLDER.replace_all(text, "%").into_owned();
    PATTERNS
        .iter()
        .filter(|(rule, _)| rule.locales.contains(&locale))
        .filter(|(_, pattern)| pattern.is_match(&text).unwrap_or(false))
        .map(|(rule, _)| rule.fix)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::check;

    #[test]
    fn broken_copy_is_named_once_per_rule() {
        for (locale, text) in [
            ("en", "Pushing..."),
            ("zh-CN", "正在推送..."),
            ("en", "Saved!"),
            ("zh-CN", "已保存！"),
            ("en", "Discarded \"%{title}\""),
            ("en", "Couldn't copy"),
            ("en", "Your agents' history"),
            ("en", "Start a new thread"),
            ("en", "Settled 3 days ago"),
            ("zh-CN", "移除“%{name}”"),
            ("zh-CN", "在Mac上"),
            ("zh-CN", "请稍候,正在连接"),
            ("zh-CN", "线程"),
            ("zh-CN", "没有可用的 Agent"),
        ] {
            assert_eq!(check(locale, text).len(), 1, "{locale} {text}");
        }
    }

    #[test]
    fn clean_copy_passes() {
        for (locale, text) in [
            ("en", "Marked “%{thread}” as done, it’s in Done…"),
            ("en", "Address this review thread at %{where}:\n\n%{text}"),
            ("zh-CN", "已完成「%{title}」，共 %{count} 个对话。"),
            ("zh-CN", "展示更多 (%{count})"),
            ("zh-CN", "%{time}前检查 · 5 分钟"),
            ("zh-CN", "支持 .env 文件：HTTP, SSE"),
            ("zh-CN", "%{agent} 已完成"),
            ("zh-CN", "Google Cloud Agent Platform"),
        ] {
            assert!(check(locale, text).is_empty(), "{locale} {text}");
        }
    }
}
