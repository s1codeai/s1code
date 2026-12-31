import { locale } from "nsh";
import { t } from "nsh/i18n";

const dynamicT = t as (key: string, params?: Record<string, unknown>) => string;

export function tn(key: string, count: number, params?: Record<string, unknown>): string {
  return dynamicT(count === 1 ? `${key}.one` : `${key}.other`, { ...params, count });
}

function pad(value: number): string {
  return String(value).padStart(2, "0");
}

export function formatDuration(ms: number): string {
  if (ms < 1000) return t("time.milliseconds", { ms: Math.max(0, Math.round(ms)) });
  if (ms < 9950) return t("time.seconds", { s: Math.round(ms / 100) / 10 });
  return formatSeconds(Math.round(ms / 1000));
}

export function formatWholeSeconds(ms: number): string {
  return formatSeconds(Math.max(0, Math.round(ms / 1000)));
}

function formatSeconds(total: number): string {
  if (total < 60) return t("time.seconds", { s: total });
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  if (hours > 0) return t("time.hoursMinutes", { h: hours, m: pad(minutes) });
  return t("time.minutesSeconds", { m: minutes, s: pad(total % 60) });
}

export function formatElapsed(ms: number): string {
  return formatSeconds(Math.max(0, Math.floor(ms / 1000)));
}

export function formatAge(fromMs: number, nowMs: number, style: "long" | "short" | "narrow" | "ago" = "long"): string {
  const seconds = Math.max(0, Math.floor((nowMs - fromMs) / 1000));
  if (seconds < 60) return style === "long" || style === "ago" ? t("time.justNow") : t("time.now");
  if (style === "ago") return t("time.ago", { time: formatAge(fromMs, nowMs) });
  const narrow = style === "narrow";
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return narrow ? t("time.narrowMinutes", { n: minutes }) : t("time.minutesAgo", { n: minutes });
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return narrow ? t("time.narrowHours", { n: hours }) : t("time.hoursAgo", { n: hours });
  const days = Math.floor(hours / 24);
  return narrow ? t("time.narrowDays", { n: days }) : t("time.daysAgo", { n: days });
}

export function joinParts(parts: string[]): string {
  return parts.join(t("list.separator"));
}

export function joinList(parts: string[]): string {
  const last = parts.at(-1) ?? "";
  if (parts.length < 2) return last;
  const first = parts.slice(0, -1).join(t("list.item"));
  const and = t("list.and");
  if (and !== and.trim()) return `${first}${and}${last}`;
  return `${first}${/[\w.)]$/.test(first) ? " " : ""}${and}${/^[\w(]/.test(last) ? " " : ""}${last}`;
}

export const clause = (text: string) => text.replace(/[.。…]+$/, "");

export function joinDots(parts: string[]): string {
  return parts.join(` ${t("list.dot")} `);
}

export function joinSentences(parts: string[]): string {
  return parts.filter(Boolean).reduce((text, next) => !text || /[。！？]$/.test(text) ? text + next : `${text} ${next}`, "");
}

export function formatClock(atMs: number, mode: "12h" | "24h", nowMs: number = Date.now(), dateStyle: "always" | "auto" = "auto"): string {
  const at = new Date(atMs);
  const now = new Date(nowMs);
  const tag = locale();
  const time = new Intl.DateTimeFormat(tag, { hour: "numeric", minute: "2-digit", hour12: mode === "12h" }).format(at);
  if (dateStyle === "auto" && at.toDateString() === now.toDateString()) return time;
  const sameYear = dateStyle === "auto" && at.getFullYear() === now.getFullYear();
  const date = new Intl.DateTimeFormat(tag, sameYear ? { month: "short", day: "numeric" } : { year: "numeric", month: "short", day: "numeric" }).format(at);
  return t("time.dateTime", { date, time });
}

export function formatStamp(atMs: number, mode: "relative" | "12h" | "24h", nowMs: number = Date.now()): string {
  return mode === "relative" ? formatAge(atMs, nowMs) : formatClock(atMs, mode, nowMs);
}

export function formatDay(day: string, nowMs: number = Date.now()): string {
  const at = new Date(`${day}T12:00:00`);
  const now = new Date(nowMs);
  if (at.toDateString() === now.toDateString()) return t("feed.today");
  if (at.toDateString() === new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1).toDateString()) return t("feed.yesterday");
  const sameYear = at.getFullYear() === now.getFullYear();
  return new Intl.DateTimeFormat(locale(), sameYear ? { month: "long", day: "numeric", weekday: "short" } : { year: "numeric", month: "long", day: "numeric" }).format(at);
}

export const slot = "\u0000";

export function splitAtSlot(text: string): { before: string; after: string } {
  const at = text.indexOf(slot);
  if (at < 0) return { before: text, after: "" };
  return { before: text.slice(0, at).trimEnd(), after: text.slice(at + slot.length).trimStart() };
}

export function memoryUse(used: number, total: number): string {
  const gib = (bytes: number) => bytes / 1024 ** 3;
  const size = (bytes: number) => new Intl.NumberFormat(locale(), { maximumFractionDigits: gib(total) >= 100 ? 0 : 1 }).format(gib(bytes));
  return `${size(used)} / ${size(total)} GB`;
}

export function storageSize(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return `${unit === 0 ? value : value.toFixed(value >= 100 ? 0 : 1)} ${units[unit]}`;
}
