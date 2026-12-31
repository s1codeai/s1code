import { signal, windowSize } from "nsh";
import { clamp } from "../lib/collections";
import { flag, json, number, persisted } from "../lib/persisted";
import { isWide } from "../ui/layout";

export type DetailsRow = "location" | "editor" | "branch" | "pr" | "issues" | "changes" | "git" | "subagents" | "tasks" | "context";

const rowDefaults: Record<DetailsRow, boolean> = {
  location: true, editor: true, branch: true, pr: true, issues: true, changes: true, git: true, subagents: true,
  tasks: false, context: true,
};

type RowOverrides = Partial<Record<DetailsRow, boolean>>;

const DEFAULT_WORKBENCH_WIDTH = 540;
const MIN_WORKBENCH_WIDTH = 360;
const MIN_CONVERSATION_WIDTH = 360;
const widthCodec = number((width) => Math.max(MIN_WORKBENCH_WIDTH, Math.round(width)));
export type WorkbenchRoom = "tools" | "browser" | "project";
const workbenchWidth = persisted("workbench-width", 0, widthCodec);
const projectWidth = persisted("workbench-width.project", MIN_WORKBENCH_WIDTH, widthCodec);
const fileTree = persisted("files-tree-open", true, flag);
export const toolsPreference = persisted("details-card", true, flag);
export const toolsBeside = persisted("tools-beside", true, flag);
export const toolsExpanded = persisted("tools-expanded", false, flag);
export const machineLoadOpen = persisted("tools-machine-load", true, flag);

const rowOverrides = persisted<RowOverrides>("details-card-rows", {}, json<RowOverrides>(overridesFrom, {}));

export type SummaryKind = "changes" | "links" | "crew";
export type ToolPanel = SummaryKind | "tasks" | "context" | "location";

export const toolsCovering = signal(false);
export const toolPanel = signal<ToolPanel | null>(null);

const toolPanels: Record<ToolPanel, true> = { changes: true, links: true, crew: true, tasks: true, context: true, location: true };
const isToolPanel = (kind: unknown): kind is ToolPanel => typeof kind === "string" && Object.hasOwn(toolPanels, kind);
const openSections = persisted<ToolPanel[]>("tools-sections", ["changes"],
  json<ToolPanel[]>((data) => Array.isArray(data) ? data.filter(isToolPanel) : undefined));

export const sectionOpen = (kind: ToolPanel) => openSections().includes(kind);

export function setSectionOpen(kind: ToolPanel, open: boolean) {
  if (sectionOpen(kind) === open) return;
  openSections.update((kinds) => open ? [...kinds, kind] : kinds.filter((other) => other !== kind));
}

const widths: Record<WorkbenchRoom, () => number> = {
  tools: () => workbenchWidth() || DEFAULT_WORKBENCH_WIDTH,
  browser: () => workbenchWidth() || Math.max(DEFAULT_WORKBENCH_WIDTH, Math.round(windowSize().width * 0.492)),
  project: () => projectWidth(),
};
export const workbenchWidthValue = (room: WorkbenchRoom = "tools") => widths[room]();
export const workbenchMinWidth = MIN_WORKBENCH_WIDTH;

export const splitWidth = signal(0);
export const besideWorkbench = () => splitWidth() - MIN_CONVERSATION_WIDTH - 1;
export const splitFits = () => isWide() && (!splitWidth() || besideWorkbench() >= MIN_WORKBENCH_WIDTH);

export const workbenchMaxWidth = () =>
  Math.max(MIN_WORKBENCH_WIDTH, Math.min(Math.round(windowSize().width * 0.7), windowSize().width - MIN_CONVERSATION_WIDTH));

export const fileTreeOpen = () => fileTree();
export const setFileTreeOpen = (open: boolean) => fileTree.set(open);
export const detailsRowVisible = (row: DetailsRow) => rowOverrides()[row] ?? rowDefaults[row];

const isDetailsRow = (row: unknown): row is DetailsRow => typeof row === "string" && Object.hasOwn(rowDefaults, row);

function overridesFrom(data: unknown): RowOverrides | undefined {
  if (Array.isArray(data)) return Object.fromEntries(data.filter(isDetailsRow).map((row) => [row, false]));
  if (!data || typeof data !== "object") return undefined;
  return Object.fromEntries(Object.entries(data).filter(([row, shown]) => isDetailsRow(row) && typeof shown === "boolean"));
}

export function setWorkbenchWidth(width: number, room: WorkbenchRoom = "tools") {
  (room === "project" ? projectWidth : workbenchWidth).set(Math.round(clamp(width, MIN_WORKBENCH_WIDTH, workbenchMaxWidth())));
}

export function setDetailsRowVisible(row: DetailsRow, visible: boolean) {
  rowOverrides.update((overrides) => {
    const next = { ...overrides };
    if (visible === rowDefaults[row]) delete next[row];
    else next[row] = visible;
    return next;
  });
}

export const resetDetailsRows = () => rowOverrides.reset();
