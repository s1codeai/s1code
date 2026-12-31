import type { ItemLayout } from "../../../store/types";
import { category, type Category } from "../../thread/describe";
import { compaction, isLive } from "../../thread/rows";
import { s1ToolName } from "../../thread/s1tools";
import { works, type Place } from "./messages";

export type Work =
  | "thinking" | "reading" | "editing" | "running" | "researching" | "looking" | "delegating" | "writing" | "using" | "compacting";

export type Doing = { work: Work; step: string; live: boolean };

const workOf: Record<Category, Work> = {
  edit: "editing",
  execute: "running",
  delegate: "delegating",
  read: "reading",
  search: "reading",
  list: "reading",
  web: "researching",
  fetch: "researching",
  call: "using",
  thought: "thinking",
  plan: "thinking",
  question: "thinking",
  secret: "thinking",
  system: "thinking",
  userMsg: "thinking",
};

const handsOut = new Set(["s1_thread_launch", "s1_thread_send", "create_threads", "delegate_task"]);

export function workOn(item: ItemLayout): Work {
  if (compaction(item)) return "compacting";
  if (item.viewedImage) return "looking";
  const tool = item.kind === "generic" ? s1ToolName(item.tool, item.target || undefined) : undefined;
  return tool && handsOut.has(tool) ? "delegating" : workOf[category(item)];
}

export function doingIn(items: ItemLayout[], places: Map<string, Place>): Doing {
  const counts = (item: ItemLayout) => works(item) || compaction(item) || places.get(item.itemId) === "undecided";
  const item = items.findLast((entry) => counts(entry) && isLive(entry)) ?? items.findLast(counts);
  if (!item) return { work: "thinking", step: "", live: false };
  return { work: item.kind === "agentMsg" ? "writing" : workOn(item), step: item.itemId, live: isLive(item) };
}

const LINGER = 2000;
const APART = 1500;

export type Pace = (turnId: string, doing: Doing, now: number) => { work: Work; again?: number };

export function createPace(): Pace {
  let turn: string | undefined;
  let last: Doing | undefined;
  let endedAt = 0;
  let shown: Work = "thinking";
  let changedAt = 0;
  return (turnId, doing, now) => {
    if (turnId !== turn) {
      turn = turnId;
      shown = doing.live ? doing.work : "thinking";
      changedAt = now;
      endedAt = now - LINGER;
    } else if (last?.live || last?.step !== doing.step) endedAt = now;
    last = doing;
    const lingers = doing.live ? 0 : Math.max(0, endedAt + LINGER - now);
    const wanted = doing.live || lingers > 0 ? doing.work : "thinking";
    const rest = wanted === shown ? 0 : Math.max(0, changedAt + APART - now);
    if (wanted !== shown && rest === 0) {
      shown = wanted;
      changedAt = now;
    }
    return { work: shown, again: rest || lingers || undefined };
  };
}
