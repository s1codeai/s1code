import type { IssueStateView } from "../../store/types";

export function issueStatus(state?: IssueStateView | null) {
  if (!state) return { icon: "info", tone: "2" } as const;
  if (state.category === "open") return { icon: "pending", tone: "success" } as const;
  if (state.name === "Done" || state.name === "Completed" || state.name === "completed") {
    return { icon: "check-circle", tone: "merged" } as const;
  }
  return { icon: "stop", tone: "2" } as const;
}
