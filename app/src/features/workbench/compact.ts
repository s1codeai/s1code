import { agents, sendMessageTo, source, type ActionResult, type AgentView, type ThreadView } from "../../store/client";

export const COMPACT_COMMAND = "/compact";

export function agentOf(thread: ThreadView): AgentView | undefined {
  return agents().find((agent) => agent.agentId === thread.agentId);
}

export function compactSupported(thread: ThreadView): boolean {
  return agentOf(thread)?.capabilities.compact === true;
}

export function compactReady(thread: ThreadView): boolean {
  return compactSupported(thread) && source() === "live" && !thread.busy && !thread.archived;
}

export function compactThread(thread: ThreadView): Promise<ActionResult> {
  return sendMessageTo(thread.envId, thread.threadId, COMPACT_COMMAND);
}
