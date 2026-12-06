import { t } from "nsh/i18n";

export function terminalRange(start: number, end: number): string {
  return start === end ? t("context.terminalLine", { start }) : t("context.terminalLines", { start, end });
}

export function terminalTitle(label: string): string {
  const number = /^Terminal (\d+)$/.exec(label)?.[1];
  return number ? t("terminal.numbered", { n: number }) : label;
}

export function terminalContextLabel(label: string): string {
  const range = /^(Terminal \d+) lines? (\d+)(?:-(\d+))?$/.exec(label);
  if (!range) return label;
  const [, terminal = "", start, end = start] = range;
  return t("context.terminalSelection", { terminal: terminalTitle(terminal), range: terminalRange(Number(start), Number(end)) });
}

export function reviewContextLabel(label: string): string {
  return label.replace(
    /(^| )(?:(?:([+L-]?\d+) to ([+L-]?\d+))|(\d+) lines)$/,
    (_match, prefix: string, start?: string, end?: string, count?: string) =>
      prefix + (count ? t("context.reviewLineCount", { count }) : t("context.reviewRange", { start: start ?? "", end: end ?? "" })),
  );
}
