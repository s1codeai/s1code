import type { IconName } from "./icons";

export type NoticeKind = "copied" | "success" | "failed" | "undo" | "problem";
export type NoticePart = { act?: () => void; gone?: () => void };
export type Notice = {
  kind: NoticeKind;
  key: string;
  icon: IconName;
  text: (count: number) => string;
  action?: () => string;
  parts: NoticePart[];
  left: number;
};
export type Notices = { shown: Notice | null; waiting: Notice[] };

export const noNotices: Notices = { shown: null, waiting: [] };

export const noticeLife: Record<NoticeKind, number> = { copied: 1_600, success: 3_000, failed: 5_000, undo: 6_000, problem: 8_000 };

const outlasts: Record<NoticeKind, boolean> = { copied: false, success: false, failed: false, undo: true, problem: true };

export function arrive({ shown, waiting }: Notices, notice: Notice): { next: Notices; dropped: Notice[] } {
  const present = shown ? [shown, ...waiting] : waiting;
  const lasting = present.filter((entry) => outlasts[entry.kind]);
  const same = lasting.find((entry) => entry.key === notice.key);
  const merged = same ? { ...notice, parts: [...same.parts, ...notice.parts] } : notice;
  const others = lasting.filter((entry) => entry !== same);
  if (notice.kind === "problem" && shown && shown !== same) {
    return { next: { shown, waiting: [...waiting.filter((entry) => entry !== same), merged] }, dropped: [] };
  }
  const superseded = (entry: Notice) => notice.kind === "undo" && entry.kind === "undo";
  return {
    next: { shown: merged, waiting: others.filter((entry) => !superseded(entry)) },
    dropped: others.filter(superseded),
  };
}

export function withdraw({ shown, waiting }: Notices, part: NoticePart): Notices {
  const without = (entry: Notice) => entry.parts.includes(part) ? { ...entry, parts: entry.parts.filter((held) => held !== part) } : entry;
  const left = waiting.map(without).filter((entry) => entry.parts.length > 0);
  const rest = shown && without(shown);
  return rest?.parts.length === 0 ? leave({ shown, waiting: left }) : { shown: rest, waiting: left };
}

export function leave({ waiting: [next, ...rest] }: Notices): Notices {
  return { shown: next ?? null, waiting: rest };
}
