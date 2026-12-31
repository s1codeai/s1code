import { agentOf, isOnline } from "../../store/session";
import { stageText } from "../../store/threads";
import type { ActionResult, ThreadView } from "../../store/types";

const COMPACT_COMMAND = "/compact";

export function isCompactCommand(text: string): boolean {
  return text.trim().toLowerCase() === COMPACT_COMMAND;
}

export function compactSupported(thread: ThreadView): boolean {
  return agentOf(thread.agentId, thread.envId)?.capabilities.compact === true;
}

export function compactReady(thread: ThreadView): boolean {
  return compactSupported(thread) && isOnline(thread.envId) && !thread.busy && !thread.archived;
}

export function compactThread(thread: ThreadView): ActionResult {
  return stageText(thread, COMPACT_COMMAND);
}
