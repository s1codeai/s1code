import { signal } from "nsh";
import { t } from "nsh/i18n";
import { json, persisted } from "../../lib/persisted";
import { latest } from "../../lib/reactive";
import { currentItemIds, currentThread, currentTurns, item } from "../../store/selection";
import { rootOf, threadKey } from "../../store/session";
import type { ItemView, ThreadView, DiffScope, GitCommitView, GitDiffFileView, GitDiffOptions, GitRefsView } from "../../store/types";
import { gitCommits, gitDiff, gitRefs } from "../../store/workbench";
import { gitRevision } from "./git";
import { patchLineTotals, turnPatch, turnsWithEdits, type PatchEdit } from "./patch";

type Options = { layout: "unified" | "split"; ignoreWhitespace: boolean; wrap: boolean; tree: boolean };
type Loaded = { patch: string; files: GitDiffFileView[]; baseRef: string | null; error: string | null };

const defaultOptions: Options = { layout: "unified", ignoreWhitespace: true, wrap: false, tree: false };

function readOptions(data: unknown): Options | undefined {
  if (!data || typeof data !== "object") return undefined;
  const saved: Partial<Record<keyof Options, unknown>> = data;
  const flagOr = (key: "ignoreWhitespace" | "wrap" | "tree") => {
    const value = saved[key];
    return typeof value === "boolean" ? value : defaultOptions[key];
  };
  return {
    layout: saved.layout === "split" || saved.layout === "unified" ? saved.layout : defaultOptions.layout,
    ignoreWhitespace: flagOr("ignoreWhitespace"),
    wrap: flagOr("wrap"),
    tree: flagOr("tree"),
  };
}

export const scope = signal<DiffScope>("base");
export const turnId = signal<string | null>(null);
export const commit = signal<GitCommitView | null>(null);
export const bases = signal<Map<string, string>>(new Map());
export const options = persisted("diff-options", defaultOptions, json(readOptions));
export const loaded = signal<Loaded | null>(null);
export const loading = signal(false);
export const refs = signal<GitRefsView | null>(null);
export const commits = signal<GitCommitView[]>([]);
export const extra = signal<Map<string, string>>(new Map());
const diffLoad = latest();
let currentDiff = diffLoad();

export function requestDiffScope(next: DiffScope, turn: string | null = null) {
  scope.set(next);
  turnId.set(turn);
}

export function setOptions(change: Partial<Options>) {
  options.update((current) => ({ ...current, ...change }));
}

function edits(): PatchEdit[] {
  return currentItemIds()
    .map((id) => item(id))
    .filter((value): value is ItemView => value !== undefined && value.kind === "editDiff" && value.status === "completed")
    .map((value) => ({ path: value.newPath ?? value.path, turnId: value.turnId, hunks: value.hunks }));
}

export function baseFor(thread: ThreadView): string | undefined {
  return bases().get(threadKey(thread));
}

export function panelTurns(): string[] {
  const edited = new Set(turnsWithEdits(edits()));
  return currentTurns()
    .filter((turn) => (turn.checkpointFiles ? turn.checkpointFiles.length > 0 : edited.has(turn.turnId)))
    .map((turn) => turn.turnId);
}

function chosenTurn(): string | null {
  return turnId() ?? currentTurns().at(-1)?.turnId ?? null;
}

function hunkSignature(turn: string | null): string {
  return edits()
    .filter((edit) => edit.turnId === turn)
    .map((edit) => `${edit.path}:${JSON.stringify(edit.hunks)}`)
    .join(",");
}

export function hasCheckpoints(): boolean {
  return currentTurns().some((turn) => turn.checkpointFiles != null);
}

export function fromHunks(): boolean {
  if (scope() !== "turn") return false;
  const chosen = chosenTurn();
  return chosen === null || currentTurns().find((turn) => turn.turnId === chosen)?.checkpointFiles == null;
}

function request(thread: ThreadView, path?: string): GitDiffOptions {
  return {
    scope: scope(),
    base: scope() === "base" ? baseFor(thread) : undefined,
    commit: scope() === "commit" ? commit()?.sha : undefined,
    turnId: scope() === "turn" ? chosenTurn() ?? undefined : undefined,
    ignoreWhitespace: options().ignoreWhitespace,
    path,
  };
}

export function load(thread: ThreadView) {
  const fresh = diffLoad();
  currentDiff = fresh;
  extra.set(new Map());
  if (fromHunks()) {
    const chosen = chosenTurn();
    loaded.set({ patch: chosen ? turnPatch(edits(), chosen, rootOf(thread)) : "", files: [], baseRef: null, error: null });
    loading.set(false);
    return;
  }
  loading.set(true);
  gitDiff(thread, request(thread))
    .then((view) => {
      if (!fresh()) return;
      loading.set(false);
      const missing = view.error === "notFound" && (scope() === "turn" || scope() === "thread");
      loaded.set({ patch: missing ? "" : view.patch, files: missing ? [] : view.files, baseRef: view.baseRef ?? null, error: missing ? null : view.error ?? null });
    })
    .catch(() => {
      if (!fresh()) return;
      loading.set(false);
      loaded.set({ patch: "", files: [], baseRef: null, error: "internal" });
    });
}

function loadLarge(thread: ThreadView, path: string) {
  const fresh = currentDiff;
  gitDiff(thread, request(thread, path))
    .then((view) => {
      if (fresh() && !view.error && view.patch.length > 0) extra.update((current) => new Map(current).set(path, view.patch));
    })
    .catch(() => {});
}

export function loadMenus(thread: ThreadView) {
  gitRefs(thread).then((view) => refs.set(view)).catch(() => {});
  gitCommits(thread, baseFor(thread)).then((view) => commits.set(view.commits)).catch(() => {});
}

function diffKey(thread: ThreadView): string {
  return [
    thread.threadId,
    scope(),
    turnId(),
    commit()?.sha,
    baseFor(thread),
    options().ignoreWhitespace,
    gitRevision(),
    fromHunks() ? hunkSignature(chosenTurn()) : "",
    scope() === "turn" || scope() === "thread" ? currentTurns().map((turn) => turn.checkpointFiles?.length ?? -1).join(",") : "",
  ].join("|");
}

export function diffRequest(): { thread: ThreadView; key: string } | null {
  const thread = currentThread();
  return thread ? { thread, key: diffKey(thread) } : null;
}

export function loadLargeHere(path: string) {
  const thread = currentThread();
  if (thread) loadLarge(thread, path);
}

export function fullPatch(): string {
  const base = loaded()?.patch ?? "";
  const added = [...extra().values()].join("");
  return base + added;
}

export function scopeLabel(): string {
  if (scope() === "uncommitted") return t("diff.scope.uncommitted");
  if (scope() === "turn") return turnId() ? t("diff.scope.turn") : t("diff.scope.latestTurn");
  if (scope() === "thread") return t("diff.scope.thread");
  if (scope() === "commit") return commit()?.short ?? t("diff.scope.commit");
  return t("diff.scope.base");
}

export function emptyText(): string {
  if (scope() === "uncommitted") return t("diff.empty.uncommitted");
  if (scope() === "turn") return t("diff.empty.turn");
  if (scope() === "thread") return t("diff.empty.thread");
  if (scope() === "commit") return t("diff.empty.commit");
  return t("diff.empty.base", { base: loaded()?.baseRef ?? "base" });
}

export function totals(): { added: number; removed: number } {
  const files = loaded()?.files ?? [];
  if (files.length > 0) return files.reduce((sum, file) => ({ added: sum.added + file.additions, removed: sum.removed + file.deletions }), { added: 0, removed: 0 });
  return patchLineTotals(fullPatch());
}
