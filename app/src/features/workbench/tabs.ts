import { t } from "nsh/i18n";
import { hasApproval } from "../../store/session";
import type { IconName } from "../../ui/icons";
import { workbenchPanes, type WorkbenchPane } from "../../shared/panes";
import { browserLabel, browserPage } from "./browser/state";
import { baseName } from "../thread/paths";
import { isSideChat, paneThread } from "./actions";

export type ChatPane = Extract<WorkbenchPane, { kind: "chat" }>;
export type TerminalPane = Extract<WorkbenchPane, { kind: "terminal" }>;

type PaneLook = { icon: IconName; label: string; testID: string };

export function terminalNumber(terminalId: string): number {
  const index = workbenchPanes().filter((pane) => pane.kind === "terminal").findIndex((pane) => pane.kind === "terminal" && pane.terminalId === terminalId);
  return Math.max(index, 0) + 1;
}

function chatLabel(pane: ChatPane): string {
  const thread = paneThread(pane);
  if (thread?.title) return thread.title;
  return isSideChat(thread) ? t("sideChat.untitled") : t("chip.subagent");
}

export function describePane(pane: WorkbenchPane): PaneLook {
  switch (pane.kind) {
    case "changes":
      return { icon: "diff", label: t("workbench.diff"), testID: "tab-changes" };
    case "history":
      return { icon: "commit", label: t("workbench.history"), testID: "tab-history" };
    case "files":
      return { icon: "folder", label: t("workbench.files"), testID: "tab-files" };
    case "crew":
      return { icon: "subagents", label: t("tools.crew"), testID: "tab-crew" };
    case "linked":
      return { icon: "pull-request", label: t("workbench.linked"), testID: "tab-linked" };
    case "pr":
      return { icon: "pull-request", label: t("pr.number", { number: pane.number }), testID: "tab-pr" };
    case "issue":
      return { icon: "info", label: pane.displayKey, testID: "tab-issue" };
    case "file":
      return { icon: "file", label: baseName(pane.path), testID: `tab-file-${pane.path}` };
    case "render":
      return { icon: "web", label: pane.title, testID: `tab-render-${pane.attachmentId}` };
    case "browser":
      return { icon: "web", label: browserLabel(pane), testID: `tab-browser-${pane.tabId}` };
    case "terminal":
      return { icon: "terminal", label: t("terminal.numbered", { n: terminalNumber(pane.terminalId) }), testID: `tab-terminal-${pane.terminalId}` };
    case "chat":
      return { icon: isSideChat(paneThread(pane)) ? "chat" : "agent", label: chatLabel(pane), testID: `tab-chat-${pane.threadId}` };
  }
}

export function paneBadge(pane: WorkbenchPane): "attention" | "busy" | null {
  if (pane.kind === "browser") {
    const page = browserPage(pane);
    if (page?.dialog) return "attention";
    return page?.loading || page?.recording ? "busy" : null;
  }
  if (pane.kind !== "chat") return null;
  if (paneThread(pane)?.pendingRequest || paneThread(pane)?.waitingOnUser || hasApproval(pane)) return "attention";
  return paneThread(pane)?.busy ? "busy" : null;
}
