import { t } from "nsh/i18n";

export function tn(key: string, count: number, params?: Record<string, unknown>): string {
  return t(count === 1 ? `${key}.one` : `${key}.other`, { ...params, count });
}

function pad(value: number): string {
  return String(value).padStart(2, "0");
}

export function formatDuration(ms: number): string {
  if (ms < 1000) return t("time.milliseconds", { ms: Math.max(0, Math.round(ms)) });
  if (ms < 9950) return t("time.seconds", { s: (ms / 1000).toFixed(1) });
  const total = Math.round(ms / 1000);
  if (total < 60) return t("time.seconds", { s: total });
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  if (hours > 0) return t("time.hoursMinutes", { h: hours, m: pad(minutes) });
  return t("time.minutesSeconds", { m: minutes, s: pad(total % 60) });
}

export function formatAge(fromMs: number, nowMs: number): string {
  const seconds = Math.max(0, Math.floor((nowMs - fromMs) / 1000));
  if (seconds < 60) return t("time.justNow");
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return t("time.minutesAgo", { n: minutes });
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return t("time.hoursAgo", { n: hours });
  return t("time.daysAgo", { n: Math.floor(hours / 24) });
}

export function joinParts(parts: string[]): string {
  return parts.join(t("list.separator"));
}
