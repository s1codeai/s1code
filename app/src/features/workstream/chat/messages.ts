import type { ItemKind, ItemLayout, TurnView } from "../../../store/types";
import { compaction, goalSaved } from "../../thread/rows";

const isWork: Record<ItemKind, boolean> = {
  userMsg: false,
  proposedPlan: false,
  question: false,
  agentMsg: false,
  contextReset: false,
  thought: false,
  plan: false,
  readSearch: true,
  editDiff: true,
  execCommand: true,
  delegation: true,
  generic: true,
  system: false,
  secretRequest: false,
  handoffRequest: false,
  linkRequest: false,
  htmlRender: false,
  sentMessage: false,
  ask: false,
  projectFile: false,
  taskNews: false,
};

export type Place = "message" | "process" | "undecided";

export const asks = (item: ItemLayout) => item.kind === "userMsg" && !item.wake && !item.movedFrom;

export const works = (item: ItemLayout) => isWork[item.kind] && !compaction(item) && !goalSaved(item);

const requests = (item: ItemLayout) => item.kind === "question" || item.kind === "secretRequest" || (item.kind === "ask" && !item.childThreadId);

export function placeMessages(items: ItemLayout[], turn: TurnView | undefined): Map<string, Place> {
  const places = new Map<string, Place>();
  let asked = false;
  let worked = false;
  let open: string[] = [];
  let last: string | undefined;
  const close = (place: Place) => {
    for (const id of open) places.set(id, place);
    open = [];
  };
  const work = () => {
    worked = true;
    close("process");
  };
  const introduce = () => {
    if (!last) return;
    open = open.filter((id) => id !== last);
    places.set(last, "message");
  };
  const hear = (answered: boolean) => {
    close("message");
    asked = answered;
    worked = false;
    last = undefined;
  };
  for (const item of items) {
    if (requests(item)) introduce();
    if (asks(item)) hear(true);
    else if (item.kind === "question") hear(item.status === "completed");
    else if (works(item)) work();
    else if (item.kind === "agentMsg") {
      last = item.itemId;
      if (item.phase === "answer" || (asked && !worked)) places.set(last, "message");
      else if (item.phase === "commentary") places.set(last, "process");
      else if (item.substantial) places.set(last, "message");
      else open.push(last);
    }
    if (item.omitsSteps) work();
  }
  if (turn && turn.endedAt == null) close("undecided");
  else if (turn?.stopReason === "cancelled" || turn?.stopReason === "failed") close("process");
  else {
    close("message");
    if (asked && last) places.set(last, "message");
  }
  return places;
}
