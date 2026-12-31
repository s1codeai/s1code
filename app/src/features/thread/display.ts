import { untracked, type JSX } from "nsh";
import type { ItemLayout } from "../../store/types";
import type { Gap, RowInput, Speaker } from "./rows";
import type { ThreadScope } from "./scope";

export type ShellRow = { kind: string; key: string; gap: Gap; inset?: true; itemId?: string };

export type RowPlace = { scope: ThreadScope; fresh: (key: string) => boolean; arrived: (key: string) => boolean; bound: () => boolean };

export interface Display<R extends ShellRow = ShellRow> {
  projector(): (input: RowInput) => R[];
  queued(items: ItemLayout[], follows: boolean): R[];
  speaker(row: R): Speaker | undefined;
  unfold(rows: () => R[], itemId: string, open: (key: string) => void, item: ItemLayout | undefined): void;
  draw(kind: R["kind"], row: () => R, place: RowPlace): JSX.Element | null;
}

export function heldRow<R extends ShellRow>(kind: string, row: () => ShellRow) {
  let last = untracked(row);
  return <K extends R["kind"]>() => {
    const value = row();
    if (value && value.kind === kind) last = value;
    return last as Extract<R, { kind: K }>;
  };
}
