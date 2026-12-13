import { signal, windowSize } from "nsh";
import { clamp, toggled } from "../lib/collections";
import { flag, json, number, persisted } from "../lib/persisted";

export type DetailsRow = "location" | "editor" | "branch" | "pr" | "issues" | "changes" | "git" | "subagents" | "context";

const DEFAULT_WORKBENCH_WIDTH = 540;
const MIN_WORKBENCH_WIDTH = 360;
const MIN_CONVERSATION_WIDTH = 360;
const workbenchWidth = persisted("workbench-width", DEFAULT_WORKBENCH_WIDTH, number((width) => Math.max(MIN_WORKBENCH_WIDTH, Math.round(width))));
const fileTree = persisted("files-tree-open", true, flag);
export const toolsPreference = persisted("details-card", true, flag);
export const toolsExpanded = persisted("tools-expanded", false, flag);

const hiddenRows = persisted<ReadonlySet<DetailsRow>>("details-card-rows", new Set(), {
  parse: json<ReadonlySet<DetailsRow>>(hiddenRowsFrom, new Set()).parse,
  format: (rows) => JSON.stringify([...rows]),
});

export type SummaryKind = "changes" | "links" | "crew";
export type ToolPanel = SummaryKind | "context" | "location";

export const temporaryTools = signal(false);
export const temporaryExpanded = signal(false);
export const toolPanel = signal<ToolPanel | null>(null);

export function dismissTools() {
  toolPanel.set(null);
  temporaryTools.set(false);
  temporaryExpanded.set(false);
}

export const workbenchWidthValue = () => workbenchWidth();
export const workbenchMinWidth = MIN_WORKBENCH_WIDTH;

export const workbenchMaxWidth = () =>
  Math.max(MIN_WORKBENCH_WIDTH, Math.min(Math.round(windowSize().width * 0.7), windowSize().width - MIN_CONVERSATION_WIDTH));

export const fileTreeOpen = () => fileTree();
export const setFileTreeOpen = (open: boolean) => fileTree.set(open);
export const detailsRowVisible = (row: DetailsRow) => !hiddenRows().has(row);

function hiddenRowsFrom(data: unknown): ReadonlySet<DetailsRow> | undefined {
  return Array.isArray(data) ? new Set(data.filter((row): row is DetailsRow => typeof row === "string")) : undefined;
}

export function setWorkbenchWidth(width: number) {
  workbenchWidth.set(Math.round(clamp(width, MIN_WORKBENCH_WIDTH, workbenchMaxWidth())));
}

export const setDetailsRowVisible = (row: DetailsRow, visible: boolean) => hiddenRows.set(toggled(hiddenRows(), row, !visible));
export const resetDetailsRows = () => hiddenRows.reset();
