import { agentOf, isOnline } from "../../store/session";
import { sendMessage } from "../../store/threads";
import type { ActionResult, ThreadView } from "../../store/types";

const COMPACT_COMMAND = "/compact";

export function compactSupported(thread: ThreadView): boolean {
  return agentOf(thread.agentId, thread.envId)?.capabilities.compact === true;
}

export function compactReady(thread: ThreadView): boolean {
  return compactSupported(thread) && isOnline(thread.envId) && !thread.busy && !thread.archived;
}

export function compactThread(thread: ThreadView): Promise<ActionResult> {
  return sendMessage(thread.envId, thread.threadId, COMPACT_COMMAND);
}
