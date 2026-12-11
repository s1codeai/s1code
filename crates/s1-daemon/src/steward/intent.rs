use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use s1_protocol::RpcError;
use s1_protocol::schedule::{MIN_INTERVAL_MS, TaskSchedule};
use s1_protocol::steward::{
    DEFAULT_IDLE_THRESHOLD_MINUTES, MAX_IDLE_THRESHOLD_MINUTES, MIN_IDLE_THRESHOLD_MINUTES,
    ProposalActionKind, StewardBriefingMode, StewardInterpretParams, StewardParserMode,
    StewardRecord, StewardSetupPreview, StewardWatchCategory,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::engine::Engine;
use crate::git::text_generation::TextGenerator;
use crate::scheduler::math::{
    default_timezone, normalize_and_validate_schedule, validate_timezone,
};

const INTERPRET_TIMEOUT: Duration = Duration::from_secs(12);
const DEFAULT_REPORT_TIME: &str = "18:00";
const WORKDAY_WEEKDAYS: [u8; 5] = [1, 2, 3, 4, 5];

#[derive(Deserialize)]
struct InterpretModelOutput {
    watch_categories: Vec<StewardWatchCategory>,
    report_schedule: Option<TaskSchedule>,
    idle_threshold_minutes: u32,
    auto_approve: Vec<ProposalActionKind>,
    briefing_mode: StewardBriefingMode,
    soul_directives: Vec<String>,
}

fn interpret_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "watch_categories": {
                "type": "array",
                "items": {
                    "type": "string",
                    "enum": [
                        "uncommitted_threads",
                        "file_overlaps",
                        "unpushed_branches",
                        "stalled_threads",
                        "pull_request_alerts",
                        "repo_cleanup",
                        "pull_request_inbox",
                        "issue_triage",
                        "local_health"
                    ]
                }
            },
            "report_schedule": {
                "anyOf": [
                    { "type": "null" },
                    {
                        "type": "object",
                        "properties": {
                            "type": { "type": "string", "enum": ["fixed_time"] },
                            "time_of_day": { "type": "string" },
                            "weekdays": {
                                "type": "array",
                                "items": { "type": "integer" }
                            }
                        },
                        "required": ["type", "time_of_day", "weekdays"],
                        "additionalProperties": false
                    },
                    {
                        "type": "object",
                        "properties": {
                            "type": { "type": "string", "enum": ["interval"] },
                            "every_ms": { "type": "integer" }
                        },
                        "required": ["type", "every_ms"],
                        "additionalProperties": false
                    }
                ]
            },
            "idle_threshold_minutes": { "type": "integer" },
            "auto_approve": {
                "type": "array",
                "items": {
                    "type": "string",
                    "enum": [
                        "delete_merged_branch",
                        "remove_stale_worktree",
                        "clear_build_caches"
                    ]
                }
            },
            "briefing_mode": {
                "type": "string",
                "enum": ["deterministic", "synthesized"]
            },
            "soul_directives": {
                "type": "array",
                "items": { "type": "string" }
            }
        },
        "required": [
            "watch_categories",
            "report_schedule",
            "idle_threshold_minutes",
            "auto_approve",
            "briefing_mode",
            "soul_directives"
        ],
        "additionalProperties": false
    })
}

fn interpret_prompt(instruction: &str, timezone: &str) -> String {
    format!(
        "Convert this user instruction for a Project Steward into structured configuration JSON.\n\
         Timezone: {timezone}\n\
         Defaults if unmentioned:\n\
         - watch_categories: uncommitted_threads, file_overlaps, unpushed_branches, stalled_threads, pull_request_alerts, repo_cleanup\n\
         - report_schedule: fixed_time 18:00 weekdays [1,2,3,4,5] (or null ONLY if silent-only / no schedule requested; weekdays [] means daily)\n\
         - idle_threshold_minutes: 30 (clamped 5..=1440)\n\
         - auto_approve: [] unless user explicitly asks to auto-clean merged branches, stale worktrees, or build caches\n\
         - briefing_mode: deterministic unless user asks for AI summary/polishing\n\
         - soul_directives: concise behavioral rules derived from the instruction\n\
         User instruction:\n{instruction}"
    )
}

fn dedup_preserve<T: PartialEq>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut out = Vec::new();
    for item in items {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

fn clean_directives(directives: Vec<String>) -> Vec<String> {
    dedup_preserve(
        directives
            .into_iter()
            .map(|entry| {
                entry
                    .trim()
                    .trim_start_matches(['-', '*', '•'])
                    .trim()
                    .to_owned()
            })
            .filter(|entry| !entry.is_empty()),
    )
}

fn harden_model_output(
    output: InterpretModelOutput,
    instruction: String,
    timezone: String,
) -> Option<StewardSetupPreview> {
    let report_schedule = match output.report_schedule {
        Some(TaskSchedule::Once { .. }) => return None,
        Some(schedule) => Some(normalize_and_validate_schedule(schedule).ok()?),
        None => None,
    };
    let watch_categories = {
        let deduped = dedup_preserve(output.watch_categories);
        if deduped.is_empty() {
            StewardWatchCategory::defaults()
        } else {
            deduped
        }
    };
    let auto_approve = dedup_preserve(
        output
            .auto_approve
            .into_iter()
            .filter(|kind| kind.allows_auto_approve()),
    );
    let idle_threshold_minutes = output
        .idle_threshold_minutes
        .clamp(MIN_IDLE_THRESHOLD_MINUTES, MAX_IDLE_THRESHOLD_MINUTES);
    let mut soul_directives = clean_directives(output.soul_directives);
    if soul_directives.is_empty() {
        soul_directives = derive_directives(&instruction);
    }
    Some(StewardSetupPreview {
        instruction,
        watch_categories,
        report_schedule,
        timezone,
        idle_threshold_minutes,
        auto_approve,
        briefing_mode: output.briefing_mode,
        soul_directives,
        parser_mode: StewardParserMode::Model,
    })
}

fn derive_directives(instruction: &str) -> Vec<String> {
    let trimmed = instruction.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let parts: Vec<String> = trimmed
        .split(['\n', ';', '；', '。'])
        .map(|part| {
            part.trim()
                .trim_start_matches(['-', '*', '•'])
                .trim()
                .to_owned()
        })
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() {
        vec![trimmed.to_owned()]
    } else {
        dedup_preserve(parts)
    }
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

fn contains_ascii_word(lower: &str, word: &str) -> bool {
    let bytes = lower.as_bytes();
    let needle = word.as_bytes();
    if needle.is_empty() || bytes.len() < needle.len() {
        return false;
    }
    let mut start = 0usize;
    while let Some(offset) = lower[start..].find(word) {
        let idx = start + offset;
        let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphabetic();
        let right = idx + needle.len();
        let right_ok = right == bytes.len() || !bytes[right].is_ascii_alphabetic();
        if left_ok && right_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn parse_chinese_numeral(token: &str) -> Option<u32> {
    if let Ok(value) = token.parse::<u32>() {
        return Some(value);
    }
    let digit = |ch: char| -> Option<u32> {
        match ch {
            '零' | '〇' => Some(0),
            '一' => Some(1),
            '二' | '两' => Some(2),
            '三' => Some(3),
            '四' => Some(4),
            '五' => Some(5),
            '六' => Some(6),
            '七' => Some(7),
            '八' => Some(8),
            '九' => Some(9),
            _ => None,
        }
    };
    let chars: Vec<char> = token.chars().collect();
    match chars.as_slice() {
        [single] => {
            if *single == '十' {
                Some(10)
            } else {
                digit(*single)
            }
        }
        ['十', unit] => digit(*unit).map(|u| 10 + u),
        [tens, '十'] => digit(*tens).map(|t| t * 10),
        [tens, '十', unit] => match (digit(*tens), digit(*unit)) {
            (Some(t), Some(u)) => Some(t * 10 + u),
            _ => None,
        },
        _ => None,
    }
}

fn adjust_period_hour(hour: u32, period: Option<&str>) -> Option<u32> {
    match period {
        Some("下午" | "傍晚" | "晚上" | "夜里") => {
            if (1..=11).contains(&hour) {
                Some(hour + 12)
            } else if hour <= 23 {
                Some(hour)
            } else {
                None
            }
        }
        Some("中午") => {
            if (1..=10).contains(&hour) {
                Some(hour + 12)
            } else if hour <= 23 {
                Some(hour)
            } else {
                None
            }
        }
        Some("上午" | "早上" | "清晨" | "凌晨") => {
            if hour == 12 {
                Some(0)
            } else if hour <= 11 {
                Some(hour)
            } else {
                None
            }
        }
        Some(_) => None,
        None => (hour <= 23).then_some(hour),
    }
}

fn parse_explicit_hhmm(lower: &str) -> Option<String> {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:^|[^0-9])(上午|早上|清晨|凌晨|中午|下午|傍晚|晚上|夜里)?\s*(\d{1,2}):(\d{2})(?:\s*(am|pm))?(?:$|[^0-9a-z])")
            .expect("valid hhmm regex")
    });
    for caps in RE.captures_iter(lower) {
        let period = caps.get(1).map(|m| m.as_str());
        let raw_hour: u32 = caps.get(2)?.as_str().parse().ok()?;
        let minute: u32 = caps.get(3)?.as_str().parse().ok()?;
        if minute > 59 {
            continue;
        }
        let hour = match caps.get(4).map(|m| m.as_str()) {
            Some("pm") if (1..=11).contains(&raw_hour) => raw_hour + 12,
            Some("pm") if raw_hour == 12 => 12,
            Some("am") if raw_hour == 12 => 0,
            Some("am") if raw_hour <= 11 => raw_hour,
            Some(_) => continue,
            None => match adjust_period_hour(raw_hour, period) {
                Some(adjusted) => adjusted,
                None => continue,
            },
        };
        if hour <= 23 {
            return Some(format!("{hour:02}:{minute:02}"));
        }
    }
    None
}

fn parse_english_ampm(lower: &str) -> Option<String> {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:^|[^0-9a-z])(\d{1,2})\s*(am|pm)(?:$|[^0-9a-z])").expect("valid ampm regex")
    });
    for caps in RE.captures_iter(lower) {
        let raw_hour: u32 = caps.get(1)?.as_str().parse().ok()?;
        if !(1..=12).contains(&raw_hour) {
            continue;
        }
        let hour = match caps.get(2)?.as_str() {
            "pm" if raw_hour == 12 => 12,
            "pm" => raw_hour + 12,
            "am" if raw_hour == 12 => 0,
            _ => raw_hour,
        };
        return Some(format!("{hour:02}:00"));
    }
    None
}

fn parse_chinese_clock_time(text: &str) -> Option<String> {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(上午|早上|清晨|凌晨|中午|下午|傍晚|晚上|夜里)?\s*(\d{1,2}|[零〇一二两三四五六七八九十]{1,3})\s*点(?:\s*(半|一刻|三刻|(\d{1,2})\s*分?))?")
            .expect("valid chinese clock regex")
    });
    for caps in RE.captures_iter(text) {
        let period = caps.get(1).map(|m| m.as_str());
        let Some(raw_hour) = parse_chinese_numeral(caps.get(2)?.as_str()) else {
            continue;
        };
        let Some(hour) = adjust_period_hour(raw_hour, period) else {
            continue;
        };
        let minute = match caps.get(3).map(|m| m.as_str()) {
            Some("半") => 30,
            Some("一刻") => 15,
            Some("三刻") => 45,
            Some(_) => match caps.get(4).and_then(|m| m.as_str().parse::<u32>().ok()) {
                Some(min) if min <= 59 => min,
                _ => continue,
            },
            None => 0,
        };
        return Some(format!("{hour:02}:{minute:02}"));
    }
    None
}

fn parse_interval_schedule(text: &str, lower: &str) -> Option<TaskSchedule> {
    static EN_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\bevery\s+(\d+)\s*(hours?|hrs?|h|minutes?|mins?|m)\b")
            .expect("valid english interval regex")
    });
    static ZH_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"每\s*(\d+)\s*(?:个\s*)?(小时|钟头|分钟|分)")
            .expect("valid chinese interval regex")
    });
    if let Some(caps) = EN_RE.captures(lower) {
        let amount: u64 = caps.get(1)?.as_str().parse().ok()?;
        let unit = caps.get(2)?.as_str();
        let ms = if unit.starts_with('h') {
            amount.saturating_mul(3_600_000)
        } else {
            amount.saturating_mul(60_000)
        };
        if ms >= MIN_INTERVAL_MS {
            return normalize_and_validate_schedule(TaskSchedule::Interval { every_ms: ms }).ok();
        }
    }
    if let Some(caps) = ZH_RE.captures(text) {
        let amount: u64 = caps.get(1)?.as_str().parse().ok()?;
        let unit = caps.get(2)?.as_str();
        let ms = if unit == "小时" || unit == "钟头" {
            amount.saturating_mul(3_600_000)
        } else {
            amount.saturating_mul(60_000)
        };
        if ms >= MIN_INTERVAL_MS {
            return normalize_and_validate_schedule(TaskSchedule::Interval { every_ms: ms }).ok();
        }
    }
    if lower.contains("every hour") || text.contains("每小时") || text.contains("每个小时") {
        return Some(TaskSchedule::Interval {
            every_ms: 3_600_000,
        });
    }
    if text.contains("每半小时") {
        return Some(TaskSchedule::Interval {
            every_ms: 1_800_000,
        });
    }
    None
}

fn parse_weekdays(text: &str, lower: &str) -> Vec<u8> {
    if contains_any(text, &["工作日", "周一到周五", "周一至周五"])
        || contains_any(lower, &["weekdays", "weekday", "workdays", "workday"])
    {
        return WORKDAY_WEEKDAYS.to_vec();
    }
    if contains_any(text, &["周末"]) || contains_any(lower, &["weekends", "weekend"]) {
        return vec![0, 6];
    }
    Vec::new()
}

fn parse_report_schedule(text: &str, lower: &str) -> Option<TaskSchedule> {
    if contains_any(text, &["仅静默", "不定时", "不要定时"])
        || contains_any(lower, &["silent only", "no schedule", "never report"])
    {
        return None;
    }
    if let Some(interval) = parse_interval_schedule(text, lower) {
        return Some(interval);
    }
    let explicit_time = parse_explicit_hhmm(lower)
        .or_else(|| parse_chinese_clock_time(text))
        .or_else(|| parse_english_ampm(lower));
    if let Some(time_of_day) = explicit_time {
        return Some(TaskSchedule::FixedTime {
            time_of_day,
            weekdays: parse_weekdays(text, lower),
        });
    }
    if contains_any(text, &["别打扰", "不打扰"]) || lower.contains("quiet") {
        return Some(TaskSchedule::FixedTime {
            time_of_day: DEFAULT_REPORT_TIME.to_owned(),
            weekdays: WORKDAY_WEEKDAYS.to_vec(),
        });
    }
    Some(TaskSchedule::FixedTime {
        time_of_day: DEFAULT_REPORT_TIME.to_owned(),
        weekdays: WORKDAY_WEEKDAYS.to_vec(),
    })
}

fn parse_idle_threshold(text: &str, lower: &str) -> u32 {
    static ZH_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"空闲\s*(\d+)\s*(分钟|分|小时)").expect("valid chinese idle regex")
    });
    static EN_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\bidle(?:\s+(?:for|over|after|more than|threshold))?\s*(\d+)\s*(hours?|hrs?|h|minutes?|mins?|m)\b",
        )
        .expect("valid english idle regex")
    });
    if let Some(caps) = ZH_RE.captures(text)
        && let Ok(value) = caps[1].parse::<u32>()
    {
        let minutes = if &caps[2] == "小时" {
            value.saturating_mul(60)
        } else {
            value
        };
        return minutes.clamp(MIN_IDLE_THRESHOLD_MINUTES, MAX_IDLE_THRESHOLD_MINUTES);
    }
    if let Some(caps) = EN_RE.captures(lower)
        && let Ok(value) = caps[1].parse::<u32>()
    {
        let minutes = if caps[2].starts_with('h') {
            value.saturating_mul(60)
        } else {
            value
        };
        return minutes.clamp(MIN_IDLE_THRESHOLD_MINUTES, MAX_IDLE_THRESHOLD_MINUTES);
    }
    DEFAULT_IDLE_THRESHOLD_MINUTES
}

fn parse_watch_categories(text: &str, lower: &str) -> Vec<StewardWatchCategory> {
    let mut categories = Vec::new();
    let mut push_if = |matched: bool, category: StewardWatchCategory| {
        if matched && !categories.contains(&category) {
            categories.push(category);
        }
    };
    push_if(
        contains_any(lower, &["未提交", "未commit", "uncommitted", "dirty"]),
        StewardWatchCategory::UncommittedThreads,
    );
    push_if(
        contains_any(text, &["冲突", "同文件", "重叠"])
            || contains_any(lower, &["overlap", "conflict"]),
        StewardWatchCategory::FileOverlaps,
    );
    push_if(
        contains_any(lower, &["未推", "未push", "unpushed"]),
        StewardWatchCategory::UnpushedBranches,
    );
    push_if(
        contains_any(text, &["卡住", "挂起", "审批"])
            || contains_any(lower, &["stalled", "waiting"]),
        StewardWatchCategory::StalledThreads,
    );
    push_if(
        contains_ascii_word(lower, "ci")
            || contains_ascii_word(lower, "pr")
            || lower.contains("pull request"),
        StewardWatchCategory::PullRequestAlerts,
    );
    push_if(
        contains_any(text, &["清理", "分支", "缓存"])
            || contains_any(lower, &["worktree", "cleanup", "cache"]),
        StewardWatchCategory::RepoCleanup,
    );
    push_if(
        contains_any(text, &["评审", "陈旧"]) || contains_any(lower, &["review", "stale pr"]),
        StewardWatchCategory::PullRequestInbox,
    );
    push_if(
        contains_any(text, &["分诊"]) || contains_any(lower, &["issue", "triage"]),
        StewardWatchCategory::IssueTriage,
    );
    push_if(
        contains_any(text, &["健康", "磁盘", "终端"]) || contains_any(lower, &["health", "disk"]),
        StewardWatchCategory::LocalHealth,
    );
    if categories.is_empty() {
        StewardWatchCategory::defaults()
    } else {
        categories
    }
}

fn parse_auto_approve(text: &str, lower: &str) -> Vec<ProposalActionKind> {
    let explicit_intent = contains_any(text, &["自动清理", "自动删除"])
        || contains_any(
            lower,
            &["auto clean", "auto-clean", "auto approve", "auto-approve"],
        );
    if !explicit_intent {
        return Vec::new();
    }
    let mut actions = Vec::new();
    if contains_any(text, &["分支"]) || contains_any(lower, &["branch"]) {
        actions.push(ProposalActionKind::DeleteMergedBranch);
    }
    if contains_any(text, &["工作树"]) || contains_any(lower, &["worktree"]) {
        actions.push(ProposalActionKind::RemoveStaleWorktree);
    }
    if contains_any(text, &["缓存"]) || contains_any(lower, &["cache"]) {
        actions.push(ProposalActionKind::ClearBuildCaches);
    }
    actions
        .into_iter()
        .filter(|kind| kind.allows_auto_approve())
        .collect()
}

fn parse_briefing_mode(text: &str, lower: &str) -> StewardBriefingMode {
    if contains_any(lower, &["ai总结", "ai 总结", "synthesized", "summarize"])
        || contains_any(text, &["润色", "总结一下"])
    {
        StewardBriefingMode::Synthesized
    } else {
        StewardBriefingMode::Deterministic
    }
}

pub(crate) fn interpret_with_rules(instruction: &str, timezone: String) -> StewardSetupPreview {
    let trimmed = instruction.trim();
    let lower = trimmed.to_ascii_lowercase();
    StewardSetupPreview {
        instruction: trimmed.to_owned(),
        watch_categories: parse_watch_categories(trimmed, &lower),
        report_schedule: parse_report_schedule(trimmed, &lower),
        timezone,
        idle_threshold_minutes: parse_idle_threshold(trimmed, &lower),
        auto_approve: parse_auto_approve(trimmed, &lower),
        briefing_mode: parse_briefing_mode(trimmed, &lower),
        soul_directives: derive_directives(trimmed),
        parser_mode: StewardParserMode::RuleFallback,
    }
}

impl Engine {
    pub(crate) async fn steward_interpret(
        &self,
        params: StewardInterpretParams,
    ) -> Result<StewardSetupPreview, RpcError> {
        let project = self.store().project(&params.project_id)?;
        if project.is_scratch() {
            return Err(RpcError::invalid_params("scratch project has no steward"));
        }
        let timezone = match params.timezone.as_deref() {
            Some(tz) => {
                validate_timezone(tz)?;
                tz.trim().to_owned()
            }
            None => default_timezone(),
        };
        let instruction = params.instruction.trim().to_owned();
        if instruction.is_empty() {
            return Ok(interpret_with_rules(&instruction, timezone));
        }
        let record = self
            .store()
            .steward(&params.project_id)?
            .map(|stored| stored.record)
            .unwrap_or_else(|| StewardRecord::disabled(params.project_id.clone(), 0));
        let fallback_agent = self.resolve_steward_agent(&project, &record);
        let settings = self.settings();
        let generator = TextGenerator::resolve(
            self.launcher(),
            settings.text_generation_model_selection.as_ref(),
            Some(fallback_agent.as_str()),
        );
        if let Some(generator) = generator {
            let prompt = interpret_prompt(&instruction, &timezone);
            let cwd = PathBuf::from(&project.workspace_root);
            let generated = tokio::time::timeout(
                INTERPRET_TIMEOUT,
                generator.generate(cwd, prompt, interpret_schema()),
            )
            .await;
            if let Ok(Ok(value)) = generated
                && let Ok(parsed) = serde_json::from_value::<InterpretModelOutput>(value)
                && let Some(preview) =
                    harden_model_output(parsed, instruction.clone(), timezone.clone())
            {
                return Ok(preview);
            }
        }
        Ok(interpret_with_rules(&instruction, timezone))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use s1_protocol::ErrorCode;
    use s1_protocol::model::{AgentKind, Capabilities};
    use s1_provider::{
        AgentRegistry, AgentSpec, BoxFuture, DriverHandle, LaunchCommand, Provider, ProviderStatus,
        SessionConfig, StartError, TextError, TextRequest,
    };

    use super::*;
    use crate::agent::launcher::Launcher;
    use crate::store::Store;

    #[test]
    fn parses_chinese_schedule_idle_categories_and_auto_clean() {
        let preview = interpret_with_rules(
            "工作日晚上6点半汇报，空闲 45 分钟提醒未提交和文件冲突，自动清理已合并分支和缓存，润色一下",
            "Asia/Shanghai".into(),
        );
        assert_eq!(preview.parser_mode, StewardParserMode::RuleFallback);
        assert_eq!(
            preview.report_schedule,
            Some(TaskSchedule::FixedTime {
                time_of_day: "18:30".into(),
                weekdays: vec![1, 2, 3, 4, 5],
            })
        );
        assert_eq!(preview.idle_threshold_minutes, 45);
        assert_eq!(
            preview.watch_categories,
            vec![
                StewardWatchCategory::UncommittedThreads,
                StewardWatchCategory::FileOverlaps,
                StewardWatchCategory::RepoCleanup,
            ]
        );
        assert_eq!(
            preview.auto_approve,
            vec![
                ProposalActionKind::DeleteMergedBranch,
                ProposalActionKind::ClearBuildCaches,
            ]
        );
        assert_eq!(preview.briefing_mode, StewardBriefingMode::Synthesized);
        assert!(!preview.soul_directives.is_empty());
    }

    #[test]
    fn parses_english_schedules_and_intervals() {
        let daily = interpret_with_rules(
            "Watch stalled threads and unpushed branches daily at 6pm, idle 2 hours",
            "UTC".into(),
        );
        assert_eq!(
            daily.report_schedule,
            Some(TaskSchedule::FixedTime {
                time_of_day: "18:00".into(),
                weekdays: vec![],
            })
        );
        assert_eq!(daily.idle_threshold_minutes, 120);
        assert_eq!(
            daily.watch_categories,
            vec![
                StewardWatchCategory::UnpushedBranches,
                StewardWatchCategory::StalledThreads,
            ]
        );

        let weekdays = interpret_with_rules("Report weekdays at 9:30 about PR CI", "UTC".into());
        assert_eq!(
            weekdays.report_schedule,
            Some(TaskSchedule::FixedTime {
                time_of_day: "09:30".into(),
                weekdays: vec![1, 2, 3, 4, 5],
            })
        );
        assert_eq!(
            weekdays.watch_categories,
            vec![StewardWatchCategory::PullRequestAlerts]
        );

        let interval = interpret_with_rules("Check every 2 hours for dirty threads", "UTC".into());
        assert_eq!(
            interval.report_schedule,
            Some(TaskSchedule::Interval {
                every_ms: 7_200_000
            })
        );

        let zh_interval = interpret_with_rules("每 30 分钟扫描工作树和未push分支", "UTC".into());
        assert_eq!(
            zh_interval.report_schedule,
            Some(TaskSchedule::Interval {
                every_ms: 1_800_000
            })
        );
        assert_eq!(
            zh_interval.watch_categories,
            vec![
                StewardWatchCategory::UnpushedBranches,
                StewardWatchCategory::RepoCleanup,
            ]
        );
    }

    #[test]
    fn quiet_defaults_and_silent_only_clears_schedule() {
        for phrase in ["别打扰我", "平时不打扰", "Keep quiet unless urgent"] {
            let preview = interpret_with_rules(phrase, "UTC".into());
            assert_eq!(
                preview.report_schedule,
                Some(TaskSchedule::FixedTime {
                    time_of_day: "18:00".into(),
                    weekdays: vec![1, 2, 3, 4, 5],
                }),
                "{phrase}"
            );
            assert_eq!(preview.watch_categories, StewardWatchCategory::defaults());
            assert!(preview.auto_approve.is_empty());
            assert_eq!(preview.briefing_mode, StewardBriefingMode::Deterministic);
        }

        for silent in ["仅静默观察", "不要定时汇报", "silent only", "never report"] {
            let preview = interpret_with_rules(silent, "UTC".into());
            assert_eq!(preview.report_schedule, None, "{silent}");
        }
    }

    #[test]
    fn auto_approve_requires_both_explicit_intent_and_safe_target() {
        let no_intent = interpret_with_rules("清理分支和worktree缓存", "UTC".into());
        assert!(no_intent.auto_approve.is_empty());

        let unsafe_target = interpret_with_rules("自动清理未提交代码和PR", "UTC".into());
        assert!(unsafe_target.auto_approve.is_empty());

        let safe_all = interpret_with_rules(
            "auto-approve stale worktrees, merged branches, and build caches",
            "UTC".into(),
        );
        assert_eq!(
            safe_all.auto_approve,
            vec![
                ProposalActionKind::DeleteMergedBranch,
                ProposalActionKind::RemoveStaleWorktree,
                ProposalActionKind::ClearBuildCaches,
            ]
        );
    }

    #[test]
    fn harden_model_output_filters_unsafe_actions_and_clamps_values() {
        let hardened = harden_model_output(
            InterpretModelOutput {
                watch_categories: vec![],
                report_schedule: Some(TaskSchedule::FixedTime {
                    time_of_day: "17:45".into(),
                    weekdays: vec![5, 1, 5],
                }),
                idle_threshold_minutes: 99_999,
                auto_approve: vec![
                    ProposalActionKind::FixFailedCi,
                    ProposalActionKind::ReviewUncommittedThread,
                    ProposalActionKind::DeleteMergedBranch,
                ],
                briefing_mode: StewardBriefingMode::Synthesized,
                soul_directives: vec!["  - Stay concise  ".into(), "".into()],
            },
            "test".into(),
            "UTC".into(),
        )
        .unwrap();
        assert_eq!(hardened.parser_mode, StewardParserMode::Model);
        assert_eq!(hardened.watch_categories, StewardWatchCategory::defaults());
        assert_eq!(
            hardened.report_schedule,
            Some(TaskSchedule::FixedTime {
                time_of_day: "17:45".into(),
                weekdays: vec![1, 5],
            })
        );
        assert_eq!(hardened.idle_threshold_minutes, MAX_IDLE_THRESHOLD_MINUTES);
        assert_eq!(
            hardened.auto_approve,
            vec![ProposalActionKind::DeleteMergedBranch]
        );
        assert_eq!(hardened.soul_directives, vec!["Stay concise"]);
    }

    struct MockModelProvider {
        response: Result<Value, TextError>,
    }

    impl Provider for MockModelProvider {
        fn capabilities(&self) -> Capabilities {
            Capabilities::native()
        }

        fn start(&self, _config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
            Box::pin(async { Err(StartError::Failed("unused".into())) })
        }

        fn probe(&self, _command: LaunchCommand) -> BoxFuture<ProviderStatus> {
            Box::pin(async { ProviderStatus::installed(Some("1.0.0".into())) })
        }

        fn text_model(&self) -> Option<&'static str> {
            Some("mock-text")
        }

        fn generate(&self, _request: TextRequest) -> BoxFuture<Result<Value, TextError>> {
            let response = self.response.clone();
            Box::pin(async move { response })
        }
    }

    #[tokio::test]
    async fn engine_interpret_uses_model_hardens_output_and_rejects_bad_timezone() {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let store = Arc::new(Store::open(&temp.path().join("daemon.db")).unwrap());
        let project = store
            .create_project(repo.to_str().unwrap(), "demo", Some("mock"), 1_000)
            .unwrap();

        let mut registry = AgentRegistry::empty();
        registry.upsert(AgentSpec::new("mock", "Mock", AgentKind::Claude, "mock"));
        let provider = Arc::new(MockModelProvider {
            response: Ok(json!({
                "watch_categories": ["uncommitted_threads", "file_overlaps"],
                "report_schedule": {
                    "type": "fixed_time",
                    "time_of_day": "19:00",
                    "weekdays": [5, 1]
                },
                "idle_threshold_minutes": 2,
                "auto_approve": ["fix_failed_ci", "delete_merged_branch"],
                "briefing_mode": "synthesized",
                "soul_directives": ["Check overlaps before merging"]
            })),
        });
        let launcher = Launcher::new(registry, Default::default()).with_instance(
            AgentSpec::new("mock", "Mock", AgentKind::Claude, "mock"),
            provider,
        );
        let engine = Engine::new(store, Arc::new(launcher), "interpret-test");
        engine.refresh_agents().await;

        let err = engine
            .steward_interpret(StewardInterpretParams {
                project_id: project.project_id.clone(),
                instruction: "Daily 19:00".into(),
                timezone: Some("Mars/Olympus".into()),
            })
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidParams);

        let preview = engine
            .steward_interpret(StewardInterpretParams {
                project_id: project.project_id,
                instruction: "Watch uncommitted and overlaps at 19:00".into(),
                timezone: Some("Asia/Shanghai".into()),
            })
            .await
            .unwrap();
        assert_eq!(preview.parser_mode, StewardParserMode::Model);
        assert_eq!(preview.timezone, "Asia/Shanghai");
        assert_eq!(preview.idle_threshold_minutes, MIN_IDLE_THRESHOLD_MINUTES);
        assert_eq!(
            preview.auto_approve,
            vec![ProposalActionKind::DeleteMergedBranch]
        );
        assert_eq!(
            preview.report_schedule,
            Some(TaskSchedule::FixedTime {
                time_of_day: "19:00".into(),
                weekdays: vec![1, 5],
            })
        );
    }

    #[tokio::test]
    async fn engine_interpret_falls_back_when_model_fails() {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let store = Arc::new(Store::open(&temp.path().join("daemon.db")).unwrap());
        let project = store
            .create_project(repo.to_str().unwrap(), "demo", Some("mock"), 1_000)
            .unwrap();

        let mut registry = AgentRegistry::empty();
        registry.upsert(AgentSpec::new("mock", "Mock", AgentKind::Claude, "mock"));
        let provider = Arc::new(MockModelProvider {
            response: Err(TextError::new("timed out")),
        });
        let launcher = Launcher::new(registry, Default::default()).with_instance(
            AgentSpec::new("mock", "Mock", AgentKind::Claude, "mock"),
            provider,
        );
        let engine = Engine::new(store, Arc::new(launcher), "interpret-fallback");
        engine.refresh_agents().await;

        let preview = engine
            .steward_interpret(StewardInterpretParams {
                project_id: project.project_id,
                instruction: "每天 18:00 汇报，自动清理已合并分支".into(),
                timezone: Some("UTC".into()),
            })
            .await
            .unwrap();
        assert_eq!(preview.parser_mode, StewardParserMode::RuleFallback);
        assert_eq!(
            preview.report_schedule,
            Some(TaskSchedule::FixedTime {
                time_of_day: "18:00".into(),
                weekdays: vec![],
            })
        );
        assert_eq!(
            preview.auto_approve,
            vec![ProposalActionKind::DeleteMergedBranch]
        );
    }
}
