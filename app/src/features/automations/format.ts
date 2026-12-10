import { t } from "nsh/i18n";
import { formatClock, formatDuration, formatStamp } from "../../i18n/format";
import { failureText } from "../../shared/failures";
import type { ScheduleKind, ScheduleRunNowResultView, ScheduledRunStatus, ScheduledTaskView } from "../../store/types";
import type { Tone } from "../../ui/styles";
import { prefs } from "../settings/prefs";

const MS_SECOND = 1_000;
const MS_MINUTE = 60 * MS_SECOND;
const MS_HOUR = 60 * MS_MINUTE;
const MS_DAY = 24 * MS_HOUR;

const weekdayLabels: Record<number, () => string> = {
  0: () => t("automations.weekday.sun"),
  1: () => t("automations.weekday.mon"),
  2: () => t("automations.weekday.tue"),
  3: () => t("automations.weekday.wed"),
  4: () => t("automations.weekday.thu"),
  5: () => t("automations.weekday.fri"),
  6: () => t("automations.weekday.sat"),
};

function clockMode(): "12h" | "24h" {
  return prefs().timeFormat === "12h" ? "12h" : "24h";
}

function intervalSpan(ms: number): string {
  if (ms >= MS_DAY && ms % MS_DAY === 0) return t("automations.span.days", { n: ms / MS_DAY });
  if (ms >= MS_HOUR && ms % MS_HOUR === 0) return t("automations.span.hours", { n: ms / MS_HOUR });
  if (ms >= MS_MINUTE && ms % MS_MINUTE === 0) return t("automations.span.minutes", { n: ms / MS_MINUTE });
  if (ms >= MS_HOUR && ms % MS_MINUTE === 0) {
    const h = Math.floor(ms / MS_HOUR);
    const m = (ms % MS_HOUR) / MS_MINUTE;
    return t("automations.span.hoursMinutes", { h, m });
  }
  return formatDuration(ms);
}

function formatWeekdays(weekdays: number[]): string {
  return weekdays
    .map((day) => weekdayLabels[day]?.())
    .filter((label): label is string => Boolean(label))
    .join(t("automations.weekdaySeparator"));
}

const scheduleFormatters: Record<ScheduleKind, (task: ScheduledTaskView) => string> = {
  once: (task) =>
    task.runAt != null
      ? t("automations.schedule.once", { when: formatClock(task.runAt, clockMode()) })
      : t("automations.schedule.onceSimple"),
  interval: (task) =>
    task.everyMs != null
      ? t("automations.schedule.interval", { span: intervalSpan(task.everyMs) })
      : t("automations.schedule.intervalSimple"),
  fixedTime: (task) => {
    const time = task.timeOfDay ?? "";
    if (task.weekdays.length === 0) return t("automations.schedule.daily", { time });
    const days = formatWeekdays(task.weekdays);
    return days ? t("automations.schedule.weekly", { days, time }) : t("automations.schedule.daily", { time });
  },
};

export function scheduleSummary(task: ScheduledTaskView): string {
  return scheduleFormatters[task.scheduleKind](task);
}

function isOnceCompleted(task: ScheduledTaskView): boolean {
  return task.scheduleKind === "once" && task.nextRunAt == null && task.lastStatus === "succeeded";
}

export function nextRunText(task: ScheduledTaskView): string {
  if (isOnceCompleted(task)) return t("automations.nextRun.completed");
  if (!task.enabled) return t("automations.nextRun.paused");
  if (task.nextRunAt != null) return formatClock(task.nextRunAt, clockMode());
  return t("automations.nextRun.none");
}

export const runStatusLabel: Record<ScheduledRunStatus, () => string> = {
  pending: () => t("automations.status.pending"),
  running: () => t("automations.status.running"),
  succeeded: () => t("automations.status.succeeded"),
  failed: () => t("automations.status.failed"),
  missed: () => t("automations.status.missed"),
  cancelled: () => t("automations.status.cancelled"),
};

export const runStatusTone: Record<ScheduledRunStatus, Tone> = {
  pending: "3",
  running: "1",
  succeeded: "success",
  failed: "destructive",
  missed: "warning",
  cancelled: "3",
};

const runErrorTexts = new Map<string, () => string>([
  ["turn_failed", () => t("automations.error.turnFailed")],
  ["thread_unavailable", () => t("automations.error.threadUnavailable")],
  ["no_available_agent", () => t("automations.error.noAvailableAgent")],
  ["agent_not_found", () => t("failure.agentNotFound")],
  ["agent_disabled", () => t("failure.agentDisabled")],
  ["agent_start_failed", () => t("failure.agentStartFailed")],
  ["agent_auth_required", () => t("failure.agentAuthRequired")],
  ["thread_busy", () => t("failure.threadBusy")],
  ["not_found", () => t("failure.unknownThread")],
  ["invalid_params", () => t("failure.generic")],
  ["disconnected", () => t("failure.disconnected")],
]);

export function runErrorText(code: string): string {
  return runErrorTexts.get(code)?.() ?? t("automations.error.unknown", { code });
}

export function lastRunSummary(task: ScheduledTaskView): string | null {
  if (!task.lastStatus) return null;
  const status = runStatusLabel[task.lastStatus]();
  const when = task.lastRunAt != null ? formatStamp(task.lastRunAt, prefs().timeFormat) : null;
  if (task.lastStatus === "failed" && task.lastError) {
    const reason = runErrorText(task.lastError);
    return when
      ? t("automations.lastResult.failedWithTime", { status, reason, when })
      : t("automations.lastResult.failed", { status, reason });
  }
  return when ? t("automations.lastResult.withTime", { status, when }) : status;
}

export function runNowErrorText(result: ScheduleRunNowResultView): string {
  return result.detail ? runErrorText(result.detail) : failureText(result.error, result.detail);
}
