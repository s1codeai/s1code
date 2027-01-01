import {
  detailsRowVisible, setSectionOpen, toolPanel, toolsBeside, toolsCovering, toolsExpanded, toolsPreference, type SummaryKind, type ToolPanel,
} from "../../shared/layout";
import { openIssue, openPullRequest, openWorkbench, showsOwnPage, toggleWorkbench, workbenchCoversChat, workbenchOpen } from "../../shared/panes";
import { currentThread } from "../../store/selection";
import type { ThreadView } from "../../store/types";
import { chatColumn } from "../../ui/appearance";
import { isNarrow } from "../../ui/layout";
import { openCrew } from "./AgentCrew";
import { openChanges } from "./ChangesSummary";
import { TOOLS_WIDTH } from "./ToolsPanel";

export const toolsOffered = () => !workbenchCoversChat() && !showsOwnPage();
export const detailsOpen = () => toolsOffered() && toolsPreference() && (toolsBeside() || !workbenchOpen());

const RAIL_RESERVE = 36;
const PANEL_RESERVE = TOOLS_WIDTH + 20;
const MIN_READING_WIDTH = 480;

const panelDocks = (width: number) => !isNarrow() && width >= MIN_READING_WIDTH + PANEL_RESERVE;
export const panelExpanded = (width: number) => !isNarrow() && (toolsCovering() || (toolsExpanded() && panelDocks(width)));
export const panelCovers = (width: number) => detailsOpen() && panelExpanded(width) && !panelDocks(width);

export function toolsClearance(width: number) {
  if (!detailsOpen()) return 0;
  const inset = panelExpanded(width) && panelDocks(width) ? PANEL_RESERVE : RAIL_RESERVE;
  return Math.max(0, Math.min(inset, chatColumn() + inset * 2 - width));
}

export function toggleDetails() {
  if (!toolsOffered()) return;
  const show = !detailsOpen();
  toolPanel.set(null);
  toolsCovering.set(false);
  if (workbenchOpen()) toolsBeside.set(show);
  if (show || !workbenchOpen()) toolsPreference.set(show);
}

export function expandTools(width: number, focus: ToolPanel[]) {
  for (const kind of focus) setSectionOpen(kind, true);
  if (panelDocks(width)) toolsExpanded.set(true);
  else toolsCovering.set(true);
  toolPanel.set(null);
}

export function collapseTools(width: number) {
  if (panelDocks(width)) toolsExpanded.set(false);
  toolsCovering.set(false);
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
  toolPanel.set(null);
  if (thread) expand[kind](thread);
}

export function toggleThreadWorkbench() {
  const kind = toolPanel();
  if (!workbenchOpen() && expandable(kind)) expandSummary(kind);
  else toggleWorkbench();
}

export const linksVisible = () => detailsRowVisible("pr") || detailsRowVisible("issues");
