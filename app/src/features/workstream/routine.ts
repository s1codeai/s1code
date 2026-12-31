import { locale } from "nsh";
import { t } from "nsh/i18n";
import { joinDots, joinList, tn } from "../../i18n/format";
import type { RoutineScheduleView, RoutineView } from "../../store/types";

const WORKDAYS = [1, 2, 3, 4, 5];
const WEEK = [1, 2, 3, 4, 5, 6, 7];
const INTERVALS = [15, 30, 60, 120, 240, 480, 720];
const MONDAY = Date.UTC(2024, 0, 1, 12);
const DAY = 24 * 60 * 60 * 1000;
export const MORNING = "09:00";

export type Repeat = "daily" | "workdays" | `day:${number}` | `every:${number}` | "custom";

const same = (a: number[], b: number[]) => a.length === b.length && a.every((day, index) => day === b[index]);
const dayName = (day: number, weekday: "long" | "short") =>
  new Intl.DateTimeFormat(locale(), { weekday, timeZone: "UTC" }).format(new Date(MONDAY + (day - 1) * DAY));

function repeatName(repeat: Exclude<Repeat, "custom">): string {
  if (repeat === "daily") return t("routine.daily");
  if (repeat === "workdays") return t("routine.workdays");
  const [kind, value] = repeat.split(":");
  const count = Number(value);
  if (kind === "day") return t("routine.weekly", { day: dayName(count, "long") });
  return count % 60 === 0 ? tn("routine.everyHours", count / 60) : tn("routine.everyMinutes", count);
}

export function repeatOf(schedule: RoutineScheduleView): Repeat {
  const days = [...schedule.weekdays].sort((a, b) => a - b);
  if (schedule.minutes != null) return days.length === 0 && INTERVALS.includes(schedule.minutes) ? `every:${schedule.minutes}` : "custom";
  if (days.length === 0 || same(days, WEEK)) return "daily";
  if (same(days, WORKDAYS)) return "workdays";
  const [only] = days;
  return days.length === 1 && only !== undefined ? `day:${only}` : "custom";
}

export function scheduleFor(repeat: Exclude<Repeat, "custom">, time: string | null | undefined): RoutineScheduleView {
  if (repeat === "daily") return { time: time ?? MORNING, weekdays: [] };
  if (repeat === "workdays") return { time: time ?? MORNING, weekdays: WORKDAYS };
  const [kind, value] = repeat.split(":");
  return kind === "day" ? { time: time ?? MORNING, weekdays: [Number(value)] } : { minutes: Number(value), weekdays: [] };
}

const choices: Exclude<Repeat, "custom">[] = ["daily", "workdays", ...WEEK.map((day) => `day:${day}` as const), ...INTERVALS.map((count) => `every:${count}` as const)];

export function repeatOptions(schedule: RoutineScheduleView): { value: Repeat; label: string }[] {
  const listed = choices.map((value): { value: Repeat; label: string } => ({ value, label: repeatName(value) }));
  return repeatOf(schedule) === "custom" ? [{ value: "custom", label: scheduleText({ ...schedule, time: undefined }) }, ...listed] : listed;
}

export function scheduleText(schedule: RoutineScheduleView): string {
  const repeat = repeatOf(schedule);
  if (repeat !== "custom") return joinDots([repeatName(repeat), schedule.time ?? ""].filter(Boolean));
  const days = joinList([...schedule.weekdays].sort((a, b) => a - b).map((day) => dayName(day, "short")));
  const every = schedule.minutes == null ? "" : tn("routine.everyMinutes", schedule.minutes);
  return joinDots([every, days, schedule.time ?? ""].filter(Boolean));
}

export function readTime(text: string): string | undefined {
  const [, hour, minute] = /^\s*(\d{1,2})\s*[:：.]?\s*(\d{2})\s*$/.exec(text) ?? /^\s*(\d{1,2})()\s*$/.exec(text) ?? [];
  if (hour === undefined || Number(hour) > 23 || Number(minute || 0) > 59) return undefined;
  return `${hour.padStart(2, "0")}:${(minute || "00").padStart(2, "0")}`;
}

export function nextText(routine: RoutineView, now: number): string {
  if (!routine.enabled) return t("routine.off");
  if (routine.nextAt == null) return "";
  const at = new Date(routine.nextAt);
  const today = new Date(now);
  const tomorrow = new Date(today.getFullYear(), today.getMonth(), today.getDate() + 1);
  const time = new Intl.DateTimeFormat(locale(), { hour: "2-digit", minute: "2-digit", hour12: false }).format(at);
  if (at.toDateString() === today.toDateString()) return t("routine.nextToday", { time });
  if (at.toDateString() === tomorrow.toDateString()) return t("routine.nextTomorrow", { time });
  const day = new Intl.DateTimeFormat(locale(), { month: "short", day: "numeric", weekday: "short" }).format(at);
  return t("routine.nextOn", { day, time });
}
