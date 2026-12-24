import { batch, cleanup, computed, signal } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { latestWrite } from "../../lib/persisted";
import { latest, task, watch } from "../../lib/reactive";
import { logShownFailure } from "../../lib/problems";
import { failureText } from "../../shared/failures";
import { agentSessionImport, agentSessionScan, createWelcomeProject } from "../../store/onboarding";
import { hasPermission, workspacesIn } from "../../store/session";
import { readImportSelection, restoreImportPaths, saveImportSelection, suggestedImports } from "../../store/welcomeSelection";
import type { ProjectCandidateView, SessionScanView, WelcomeImportSelection } from "../../store/types";

export function projectImports(envId: string, review: () => boolean, automatic: boolean) {
  const writable = () => hasPermission(envId, "operate");
  const scan = signal<SessionScanView | null>(null);
  const selection = signal<WelcomeImportSelection | null>(null);
  const completed = signal(new Set<string>());
  const failed = signal(new Map<string, string>());
  const progress = signal("");
  const scanError = signal<string | null>(null);
  const saveError = signal(false);
  const paths = computed(() => (scan()?.candidates ?? []).map((entry) => entry.path));
  const entries = computed(() => new Map(scan()?.candidates.map((entry) => [entry.path, entry])));
  const existing = computed(() => new Map(workspacesIn(envId).map((item) => [item.workspaceRoot, item.projectId])));
  const created = new Map<string, string>();
  const projectId = (entry: ProjectCandidateView) => existing().get(entry.path) ?? created.get(entry.path) ?? entry.projectId;
  const alreadyAdded = (entry: ProjectCandidateView) => entry.alreadyImported || existing().has(entry.path);
  const suggested = computed(() => {
    const result = scan();
    if (!result) return new Set<string>();
    return suggestedImports(result.candidates.filter((entry) => !alreadyAdded(entry)), result.scannedAt);
  });
  const selected = computed(() => restoreImportPaths(paths(), selection(), suggested()));
  const changed = latest();
  cleanup(() => { changed(); });
  const write = latestWrite((error) => {
    logShownFailure("Could not save history selection", error);
    saveError.set(true);
  });
  const save = (next: WelcomeImportSelection | null) => write(async () => {
    await saveImportSelection(envId, next);
    saveError.set(false);
  });
  const choose = (keys: Set<string>, knownKeys = paths()) => {
    const next = { knownKeys, keys: knownKeys.filter((key) => keys.has(key)), optedOut: keys.size === 0 };
    selection.set(next);
    return save(next);
  };
  const toggle = (path: string, on: boolean) => {
    const keys = new Set(selected());
    if (on) keys.add(path);
    else keys.delete(path);
    const saved = selection();
    const known = saved?.optedOut ? paths() : [...new Set(saved?.knownKeys).add(path)];
    void choose(keys, known);
  };
  const find = task(async (onlySaved = false) => {
    const current = changed();
    scanError.set(null);
    try {
      const saved = scan() ? selection() : await readImportSelection(envId);
      if (!current() || (onlySaved && !saved) || !writable()) return;
      const result = await agentSessionScan(envId);
      if (!current() || !writable()) return;
      if (result.error) {
        scanError.set(failureText(result.error));
        return;
      }
      batch(() => {
        scan.set(result);
        selection.set(saved);
      });
    } catch (error) {
      if (!current()) return;
      logShownFailure("Could not load project history", error);
      scanError.set(failureText(null));
    }
  });
  watch(computed(() => review() && writable()), (available) => {
    if (available && !scan()) void find(!automatic);
  });
  const imported = signal(0);
  let landed: string | undefined;
  let fallback: string | undefined;
  const importOne = async (entry: ProjectCandidateView) => {
    if (!writable()) return t("welcome.noAccess");
    let id = projectId(entry);
    if (!id) {
      const added = await createWelcomeProject(envId, entry.path);
      if (!added.ok || !added.id) return failureText(added.code);
      created.set(entry.path, added.id);
      id = added.id;
    }
    if (!writable()) return t("welcome.noAccess");
    const reply = await agentSessionImport(envId, id, entry.path);
    if (reply.error) return failureText(reply.error);
    if (reply.importedCount > 0) landed ??= id;
    imported.update((n) => n + reply.importedCount);
    if (reply.skippedCount) return tn("welcome.skipped", reply.skippedCount);
    fallback ??= id;
    return null;
  };
  const run = async () => {
    const remaining = new Set(selected());
    const misses = new Map<string, string>();
    const all = remaining.size;
    failed.set(new Map());
    await choose(remaining);
    for (const [path, entry] of entries()) {
      if (!remaining.has(path)) continue;
      progress.set(t("welcome.progress", { name: entry.title, index: all - remaining.size + misses.size + 1, total: all }));
      const problem = await importOne(entry).catch((error: unknown) => {
        logShownFailure("Could not import conversations", error);
        return failureText(null);
      });
      if (problem) {
        misses.set(path, problem);
        failed.set(new Map(misses));
      } else {
        completed.set(new Set(completed()).add(path));
        remaining.delete(path);
        await choose(remaining);
      }
    }
    progress.set("");
    return remaining.size === 0;
  };
  return {
    scan, selected, alreadyAdded, completed, failed, imported, progress, scanError, saveError, find, choose, toggle, writable, run,
    landing: () => landed ?? fallback,
    clear: () => save(null),
    available: () => paths().filter((path) => !completed().has(path)),
  };
}

export type ProjectImports = ReturnType<typeof projectImports>;
