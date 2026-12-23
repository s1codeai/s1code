import {
  detailsRowVisible, dismissTools, setSectionOpen, temporaryExpanded, temporaryTools, toolPanel, toolsExpanded, toolsPreference,
  type SummaryKind, type ToolPanel,
} from "../../shared/layout";
import { openIssue, openPullRequest, openWorkbench, toggleWorkbench, workbenchOpen } from "../../shared/panes";
import { currentThread } from "../../store/selection";
import type { ThreadView } from "../../store/types";
import { chatColumn } from "../../ui/appearance";
import { isNarrow } from "../../ui/layout";
import { openCrew } from "./AgentCrew";
import { openChanges } from "./ChangesSummary";
import { TOOLS_WIDTH } from "./ToolsPanel";

export const railPinned = () => !workbenchOpen() && toolsPreference();
export const detailsOpen = () => temporaryTools() || railPinned();

const RAIL_RESERVE = 36;
const PANEL_RESERVE = TOOLS_WIDTH + 20;
const MIN_READING_WIDTH = 480;

export const panelDocks = (width: number) => !isNarrow() && width >= MIN_READING_WIDTH + PANEL_RESERVE;
export const panelExpanded = (width: number) => !isNarrow() && (temporaryExpanded() || (toolsExpanded() && panelDocks(width)));

export const panelCovers = () => !isNarrow() && detailsOpen() && temporaryExpanded();

export function toolsClearance(width: number) {
  if (!detailsOpen()) return 0;
  const inset = !temporaryExpanded() && toolsExpanded() && panelDocks(width) ? PANEL_RESERVE : RAIL_RESERVE;
  return Math.max(0, Math.min(inset, chatColumn() + inset * 2 - width));
}

export function toggleDetails() {
  toolPanel.set(null);
  temporaryExpanded.set(false);
  if (workbenchOpen()) temporaryTools.update((shown) => !shown);
  else if (temporaryTools()) temporaryTools.set(false);
  else toolsPreference.update((shown) => !shown);
}

export function revealContext() {
  if (!detailsOpen()) temporaryTools.set(true);
  toolPanel.set("context");
}

export function expandTools(persist: boolean, focus: ToolPanel[]) {
  for (const kind of focus) setSectionOpen(kind, true);
  if (persist) toolsExpanded.set(true);
  else temporaryExpanded.set(true);
  toolPanel.set(null);
}

export function collapseTools() {
  toolsExpanded.set(false);
  temporaryExpanded.set(false);
  toolPanel.set(null);
}

export function openLinkedItems(thread: ThreadView) {
  const [pr] = thread.pullRequests;
  const [issue] = thread.issues;
  if (thread.pullRequests.length + thread.issues.length === 1) {
    if (pr) return openPullRequest(thread, pr);
    if (issue) return openIssue(thread, issue);
  }
  openWorkbench("linked");
}

const expand: Record<SummaryKind, (thread: ThreadView) => void> = {
  changes: openChanges,
  links: openLinkedItems,
  crew: openCrew,
};

export const expandable = (kind: ToolPanel | null): kind is SummaryKind => kind === "changes" || kind === "links" || kind === "crew";

export function expandSummary(kind: SummaryKind) {
  const thread = currentThread();
  dismissTools();
  if (thread) expand[kind](thread);
}

export function toggleThreadWorkbench() {
  const kind = toolPanel();
  const pinnedOpen = toolsExpanded() || temporaryExpanded();
  if (!workbenchOpen() && !pinnedOpen && expandable(kind)) expandSummary(kind);
  else toggleWorkbench();
}

export const linksVisible = () => detailsRowVisible("pr") || detailsRowVisible("issues");
