import { windowSize } from "nsh";
import { clamp, toggled } from "../lib/collections";
import { flag, json, number, persisted } from "../lib/persisted";

export type DetailsRow = "location" | "editor" | "branch" | "pr" | "issues" | "changes" | "git" | "subagents" | "automations" | "steward" | "context";

const DEFAULT_WORKBENCH_WIDTH = 540;
const MIN_WORKBENCH_WIDTH = 360;
const MIN_CONVERSATION_WIDTH = 360;
const workbenchWidth = persisted("workbench-width", DEFAULT_WORKBENCH_WIDTH, number((width) => Math.max(MIN_WORKBENCH_WIDTH, Math.round(width))));
const fileTree = persisted("files-tree-open", true, flag);
const details = persisted("details-card", false, flag);

const hiddenRows = persisted<ReadonlySet<DetailsRow>>("details-card-rows", new Set(), {
  parse: json<ReadonlySet<DetailsRow>>(hiddenRowsFrom, new Set()).parse,
  format: (rows) => JSON.stringify([...rows]),
});

const contextOpen = persisted("details-context-open", false, flag);
const crewOpen = persisted("details-crew-open", false, flag);

export const workbenchWidthValue = () => workbenchWidth();
export const workbenchMinWidth = MIN_WORKBENCH_WIDTH;

export const workbenchMaxWidth = () =>
  Math.max(MIN_WORKBENCH_WIDTH, Math.min(Math.round(windowSize().width * 0.7), windowSize().width - MIN_CONVERSATION_WIDTH));

export const fileTreeOpen = () => fileTree();
export const setFileTreeOpen = (open: boolean) => fileTree.set(open);
export const detailsOpen = () => details();
export const detailsRowVisible = (row: DetailsRow) => !hiddenRows().has(row);
export const contextExpanded = () => contextOpen();
export const crewExpanded = () => crewOpen();
export const toggleCrewExpanded = () => crewOpen.set(!crewOpen());
export const toggleContextExpanded = () => contextOpen.set(!contextOpen());

function hiddenRowsFrom(data: unknown): ReadonlySet<DetailsRow> | undefined {
  return Array.isArray(data) ? new Set(data.filter((row): row is DetailsRow => typeof row === "string")) : undefined;
}

export function setWorkbenchWidth(width: number) {
  workbenchWidth.set(Math.round(clamp(width, MIN_WORKBENCH_WIDTH, workbenchMaxWidth())));
}

export const toggleDetails = () => details.set(!details());

export function revealContext() {
  if (!details()) details.set(true);
  if (!contextOpen()) contextOpen.set(true);
  if (hiddenRows().has("context")) setDetailsRowVisible("context", true);
}

export const setDetailsRowVisible = (row: DetailsRow, visible: boolean) => hiddenRows.set(toggled(hiddenRows(), row, !visible));
export const resetDetailsRows = () => hiddenRows.reset();
