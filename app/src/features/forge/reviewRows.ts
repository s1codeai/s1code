import { computed } from "nsh";
import { t } from "nsh/i18n";
import type { ForgeAttention, ForgeEntryView, ForgeGroup } from "../../store/types";
import { rowEntry, reviewEntryKey } from "./targets";

export type RowGroup = { key: ForgeGroup | "results"; label?: string; rows: ForgeEntryView[] };

const groupLabels: Record<ForgeGroup, () => string> = {
  needsMe: () => t("review.needsMe"), mine: () => t("review.mine"), others: () => t("review.others"),
};
const groupKeys = Object.keys(groupLabels) as ForgeGroup[];

const time = (row: ForgeEntryView, newest: boolean) => Date.parse((newest ? row.createdAt : row.updatedAt) ?? "") || 0;

function interleave(lists: ForgeEntryView[][], newest: boolean): ForgeEntryView[] {
  const [first = [], second = []] = lists;
  if (!first.length || !second.length) return first.length ? first : second;
  return [...first, ...second].sort((a, b) => time(b, newest) - time(a, newest));
}

export function rowGroups(lists: ForgeEntryView[][], newest: boolean): RowGroup[] {
  if (lists.every((rows) => rows.every((row) => !row.group))) return [{ key: "results", rows: interleave(lists, newest) }];
  return groupKeys.map((key) => ({
    key, label: groupLabels[key](), rows: interleave(lists.map((rows) => rows.filter((row) => (row.group ?? "others") === key)), newest),
  }));
}

export const rowId = (row: ForgeEntryView) => reviewEntryKey(rowEntry(row));

type Held = { id: string; view: string; group: RowGroup["key"]; index: number; row: ForgeEntryView };

function locate(groups: RowGroup[], id: string) {
  for (const { key, rows } of groups) {
    const index = rows.findIndex((row) => rowId(row) === id);
    const row = rows[index];
    if (row) return { group: key, index, row };
  }
  return undefined;
}

export function holdRow(groups: RowGroup[], id: string | undefined, view: string, before: Held | undefined): { groups: RowGroup[]; held?: Held } {
  if (!id) return { groups };
  const now = locate(groups, id);
  const held = before?.id === id && before.view === view && groups.some(({ key }) => key === before.group) ? before : undefined;
  if (!held) return { groups, held: now && { id, view, ...now } };
  if (now?.group === held.group) return { groups, held: { ...held, ...now } };
  const row = now?.row ?? held.row;
  return {
    held: { ...held, row },
    groups: groups.map((group) => {
      const rows = group.rows.filter((entry) => rowId(entry) !== id);
      if (group.key === held.group) rows.splice(held.index, 0, row);
      return { ...group, rows };
    }),
  };
}

export function useHeldRow(groups: () => RowGroup[], selected: () => string | undefined, view: () => string): () => RowGroup[] {
  const placed = computed<ReturnType<typeof holdRow>>((before?: ReturnType<typeof holdRow>) => holdRow(groups(), selected(), view(), before?.held));
  return () => placed().groups;
}

type RowTone = "2" | "3" | "success" | "warning" | "destructive";
export const attentionLook: Record<ForgeAttention, { label: () => string; tone: RowTone }> = {
  reviewRequested: { label: () => t("review.askedYou"), tone: "2" },
  conflicts: { label: () => t("pr.conflicts"), tone: "destructive" },
  changesRequested: { label: () => t("pr.changesRequested"), tone: "warning" },
  checksFailed: { label: () => t("pr.checksFailed"), tone: "destructive" },
  readyToMerge: { label: () => t("pr.readyToMerge"), tone: "success" },
};
