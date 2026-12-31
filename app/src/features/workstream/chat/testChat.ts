import type { ItemLayout, TurnView } from "../../../store/types";

export const MINUTE = 60_000;

export function chatOf(turnId: string, startedAt: number, stopReason?: TurnView["stopReason"]) {
  const turn = { turnId, startedAt, endedAt: startedAt + MINUTE, stopReason } as TurnView;
  let serial = 0;
  const item = (kind: ItemLayout["kind"], extra: Partial<ItemLayout> = {}): ItemLayout => ({
    itemId: `${turnId}${serial++}`, turnId, kind, status: "completed", text: "", images: [], attachments: [], createdAt: startedAt + serial,
    target: "", path: "", tool: "", webSearch: false, wake: false, wokenBy: [], substantial: false, omitsSteps: false, ...extra,
  });
  return {
    turn, item,
    says: (text: string, extra: Partial<ItemLayout> = {}) => item("agentMsg", { text, ...extra }),
    asks: (text: string) => item("userMsg", { text }),
    thinks: () => item("thought"),
    compacts: () => item("generic", { tool: "context_compaction" }),
    posts: () => item("generic", { tool: "mcp__s1code__project_post" }),
    wants: (extra: Partial<ItemLayout> = {}) => item("ask", { status: "pending", ...extra }),
    answers: (card: ItemLayout, text: string) => item("userMsg", { text, answersAsk: card.itemId }),
    sends: (threadId: string) => item("delegation", { childThreadId: threadId, target: threadId }),
    follows: (threadId: string) => item("generic", { childThreadId: threadId, tool: "mcp__s1code__s1_thread_send" }),
    wakes: (...results: [threadId: string, text: string][]) =>
      item("userMsg", { wake: true, wokenBy: results.map(([threadId, text]) => ({ threadId, title: threadId, text, status: "completed" as const })) }),
    runs: (status: ItemLayout["status"] = "completed") => item("execCommand", { status, target: "cargo test" }),
    reads: (status: ItemLayout["status"] = "completed") => item("readSearch", { status, action: "read", target: "src/rows.ts" }),
  };
}
