import { computed, signal } from "nsh";
import { t } from "nsh/i18n";
import { json, persisted } from "../../lib/persisted";
import { latest, watch } from "../../lib/reactive";
import { mainFeed } from "../../store/feed";
import { currentEnvId, currentThread, currentTurns } from "../../store/selection";
import { isOnline, LOCAL, rootOf, settingsIn, threadKey } from "../../store/session";
import type { DiffScope, FailureCode, GitCommitView, GitDiffOptions, GitDiffView, ItemView, ThreadView } from "../../store/types";
import { gitCommits, gitDiff, gitRefs } from "../../store/workbench";
import { gitRevision } from "./git";
import { patchLineTotals, turnPatch, turnsWithEdits, type PatchEdit } from "./patch";

type Loaded = { key: string; view: GitDiffView };
type LargeFile = { kind: "loading" | "error" } | { kind: "loaded"; patch: string };

export const scope = signal<DiffScope>("base");
export const turnId = signal<string | null>(null);
export const commit = signal<GitCommitView | null>(null);
const bases = signal<Map<string, string>>(new Map());
export const tree = persisted("diff-options", { tree: false }, json((data) => {
  if (!data || typeof data !== "object" || !("tree" in data) || typeof data.tree !== "boolean") return undefined;
  return { tree: data.tree };
}));
export const wrapOverride = signal<boolean | null>(null);
export const whitespaceOverride = signal<boolean | null>(null);
export const diffEnvironment = () => currentEnvId() ?? LOCAL;
export const diffSettings = () => settingsIn(diffEnvironment()).diff;
export const wrapLines = () => wrapOverride() ?? diffSettings().wrapLines;
export const ignoreWhitespace = () => whitespaceOverride() ?? diffSettings().ignoreWhitespace;

export function trackDiffDefaults() {
  watch(computed(() => [diffEnvironment(), diffSettings().ignoreWhitespace].join(":")), () => whitespaceOverride.set(null));
  watch(computed(() => [diffEnvironment(), diffSettings().wrapLines].join(":")), () => wrapOverride.set(null));
}

const result = signal<Loaded | null>(null);
export const loaded = () => {
  const current = result();
  return current && current.key === comparisonKey() ? current.view : null;
};

export const loading = signal(false);
type Menus = { key: string; refs?: Awaited<ReturnType<typeof gitRefs>>; commits?: Awaited<ReturnType<typeof gitCommits>> };
const menus = signal<Menus | null>(null);
const currentMenus = () => {
  const current = menus();
  return current?.key === menuRequest()?.comparison ? current : null;
};
export const refs = () => currentMenus()?.refs;
export const history = () => currentMenus()?.commits;
export const largeFiles = signal<Map<string, LargeFile>>(new Map());
const diffLoad = latest();
const menuLoad = latest();
let currentDiff = diffLoad();

export function requestDiffScope(next: DiffScope, turn: string | null = null) {
  scope.set(next);
  turnId.set(turn);
}

const edits = computed((): PatchEdit[] => {
  return mainFeed.itemIds()
    .map(mainFeed.itemForRowLayout)
    .filter((value): value is ItemView => value !== undefined && value.kind === "editDiff" && value.status === "completed")
    .map((value) => ({ path: value.newPath ?? value.path, turnId: value.turnId, hunks: value.hunks }));
});

const checkoutKey = (thread: ThreadView) => JSON.stringify([threadKey(thread), rootOf(thread)]);
export const baseFor = (thread: ThreadView) => bases().get(checkoutKey(thread));

export function selectDiffBase(thread: ThreadView, base?: string) {
  if (baseFor(thread) === base) return;
  bases.update((current) => {
    const next = new Map(current);
    if (base === undefined) next.delete(checkoutKey(thread));
    else next.set(checkoutKey(thread), base);
    return next;
  });
}

export function panelTurns(): string[] {
  const edited = turnsWithEdits(edits());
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

function request(thread: ThreadView): GitDiffOptions {
  return {
    scope: scope(),
    base: scope() === "base" ? baseFor(thread) : undefined,
    commit: scope() === "commit" ? commit()?.sha : undefined,
    turnId: scope() === "turn" ? chosenTurn() ?? undefined : undefined,
    ignoreWhitespace: !fromHunks() && ignoreWhitespace(),
  };
}

function emptyDiff(error: FailureCode | null = null): GitDiffView {
  return { patch: "", files: [], baseRef: null, truncated: false, error };
}

function comparisonKey(thread = currentThread()): string | null {
  if (!thread) return null;
  return JSON.stringify([threadKey(thread), rootOf(thread), request(thread), fromHunks()]);
}

export const diffScopeKey = () => {
  const thread = currentThread();
  if (!thread) return null;
  const { scope, base, commit, turnId } = request(thread);
  return JSON.stringify([threadKey(thread), rootOf(thread), scope, base, commit, turnId]);
};

export function diffRequest() {
  const thread = currentThread();
  if (!thread) return null;
  const key = JSON.stringify([
    comparisonKey(thread),
    isOnline(thread.envId),
    gitRevision(),
    fromHunks() ? hunkSignature(chosenTurn()) : "",
    scope() === "turn" || scope() === "thread" ? currentTurns().map((turn) => turn.checkpointFiles?.length ?? -1) : [],
  ]);
  return { thread, key };
}

export function load(thread: ThreadView) {
  const comparison = comparisonKey(thread);
  if (!comparison) return;
  const options = request(thread);
  const fresh = diffLoad();
  currentDiff = fresh;
  const finish = (view: GitDiffView) => {
    if (!fresh()) return;
    largeFiles.set(new Map());
    result.set({ key: comparison, view });
    loading.set(false);
  };
  if (fromHunks()) {
    const chosen = chosenTurn();
    finish({ ...emptyDiff(), patch: chosen ? turnPatch(edits(), chosen, rootOf(thread)) : "" });
    return;
  }
  loading.set(true);
  gitDiff(thread, options)
    .then((view) => {
      const missing = view.error === "notFound" && (options.scope === "turn" || options.scope === "thread");
      finish(missing ? emptyDiff() : view);
    })
    .catch(() => finish(emptyDiff("internal")));
}

export function loadLargeHere(path: string) {
  const thread = currentThread();
  if (!thread || loading() || largeFiles().get(path)?.kind === "loading") return;
  const fresh = currentDiff;
  const update = (value: LargeFile) => {
    if (fresh()) largeFiles.update((current) => new Map(current).set(path, value));
  };
  update({ kind: "loading" });
  gitDiff(thread, { ...request(thread), path }).then((view) => {
    update(view.error || !view.patch ? { kind: "error" } : { kind: "loaded", patch: view.patch });
  }).catch(() => update({ kind: "error" }));
}

export function menuRequest() {
  const thread = currentThread();
  if (!thread) return null;
  const base = baseFor(thread);
  const comparison = JSON.stringify([threadKey(thread), rootOf(thread), base]);
  return { thread, base, comparison, key: JSON.stringify([comparison, isOnline(thread.envId), gitRevision()]) };
}

export function loadMenus(target: NonNullable<ReturnType<typeof menuRequest>>) {
  const fresh = menuLoad();
  const { thread, base, comparison } = target;
  const show = (part: Omit<Menus, "key">) => {
    if (!fresh()) return;
    menus.update((previous) => ({ ...(previous?.key === comparison ? previous : {}), key: comparison, ...part }));
  };
  void gitRefs(thread).then((refs) => show({ refs }), () => show({ refs: { defaultBase: null, branches: [], error: "internal" } }));
  void gitCommits(thread, base).then((commits) => show({ commits }), () => show({ commits: { commits: [], error: "internal" } }));
}

export function fullPatch(): string {
  const view = loaded();
  if (!view || view.error) return "";
  const added = [...largeFiles().values()].flatMap((file) => file.kind === "loaded" ? [file.patch] : []).join("");
  return view.patch + added;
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

export function fileTotals(files: GitDiffView["files"], selected?: ReadonlySet<string>) {
  let added = 0;
  let removed = 0;
  for (const file of files) {
    if (selected && !selected.has(file.path)) continue;
    added += file.additions;
    removed += file.deletions;
  }
  return { added, removed };
}

export function totals(): { added: number; removed: number } {
  const files = loaded()?.files;
  return files?.length ? fileTotals(files) : patchLineTotals(fullPatch());
}
