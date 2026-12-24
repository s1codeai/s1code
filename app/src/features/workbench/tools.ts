import {
  detailsRowVisible, setSectionOpen, toolPanel, toolsBesideWorkbench, toolsCovering, toolsExpanded, toolsPreference,
  type SummaryKind, type ToolPanel, type ToolsHost,
} from "../../shared/layout";
import { openIssue, openPullRequest, openWorkbench, toggleWorkbench, workbenchOpen } from "../../shared/panes";
import { currentThread } from "../../store/selection";
import type { ThreadView } from "../../store/types";
import { chatColumn } from "../../ui/appearance";
import { isNarrow } from "../../ui/layout";
import { openCrew } from "./AgentCrew";
import { openChanges } from "./ChangesSummary";
import { TOOLS_WIDTH } from "./ToolsPanel";

const railChoice = () => workbenchOpen() ? toolsBesideWorkbench : toolsPreference;

export const detailsOpen = () => railChoice()();

const RAIL_RESERVE = 36;
const PANEL_RESERVE = TOOLS_WIDTH + 20;
const MIN_READING_WIDTH = 480;

export type ToolsPlace = { over: ToolsHost; width: number };

const panelDocks = ({ width }: ToolsPlace) => !isNarrow() && width >= MIN_READING_WIDTH + PANEL_RESERVE;
const wantsPanel = () => toolsExpanded() || toolsCovering() !== null;
export const panelExpanded = (place: ToolsPlace) => !isNarrow() && (toolsCovering() === place.over || (wantsPanel() && panelDocks(place)));
export const panelCovers = (place: ToolsPlace) => detailsOpen() && panelExpanded(place) && !panelDocks(place);

export function toolsReserve(place: ToolsPlace) {
  if (!detailsOpen()) return 0;
  return panelExpanded(place) && panelDocks(place) ? PANEL_RESERVE : RAIL_RESERVE;
}

export function toolsClearance(width: number) {
  const inset = toolsReserve({ over: "chat", width });
  return Math.max(0, Math.min(inset, chatColumn() + inset * 2 - width));
}

export function toggleDetails() {
  toolPanel.set(null);
  toolsCovering.set(null);
  railChoice().update((shown) => !shown);
}

export function expandTools(place: ToolsPlace, focus: ToolPanel[]) {
  for (const kind of focus) setSectionOpen(kind, true);
  if (panelDocks(place)) toolsExpanded.set(true);
  else toolsCovering.set(place.over);
  toolPanel.set(null);
}

export function collapseTools(place: ToolsPlace) {
  if (panelDocks(place)) toolsExpanded.set(false);
  toolsCovering.set(null);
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
