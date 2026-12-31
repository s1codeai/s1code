import { computed, resource, signal } from "nsh";
import { watch } from "../../lib/reactive";
import { newThreadProject } from "../../store/selection";
import { isLive, isOnline, isScratch, projectKey, settingsIn } from "../../store/session";
import { knownWorktreeOptions, projectWorktreeOptions, startsInCheckout } from "../../store/threads";
import { gitInfoRevision, type GitInitTarget } from "../workbench/git";
import { pendingClone } from "./CloneProgress";

export const draftGitTarget = signal<GitInitTarget | undefined>(undefined);

export function createNewThreadGitOptions() {
  const project = () => {
    const current = newThreadProject();
    return isLive() && current && !isScratch(current) && !pendingClone(current) ? current : null;
  };
  const request = computed(() => {
    const current = project();
    return current && isOnline(current.envId) ? JSON.stringify([projectKey(current), gitInfoRevision()]) : null;
  });
  const loaded = resource(request, async () => {
    const current = project();
    if (!current) return null;
    const found = await projectWorktreeOptions(current).catch(() => null);
    return found || isOnline(current.envId) ? { key: projectKey(current), available: Boolean(found) } : null;
  });
  const options = computed(() => {
    const current = project();
    if (!current) return undefined;
    const found = loaded();
    if (found?.key === projectKey(current) && !found.available) return null;
    settingsIn(current.envId);
    return knownWorktreeOptions(current);
  });
  const initTarget = (): GitInitTarget | undefined => {
    const current = project();
    return current && isOnline(current.envId) && options()?.repository === false
      ? { envId: current.envId, cwd: current.workspaceRoot }
      : undefined;
  };
  watch(initTarget, (target) => {
    draftGitTarget.set(target);
    return () => draftGitTarget.set(undefined);
  });
  const prefersWorktree = () => {
    const current = project();
    return options()?.preferWorktree ?? (current !== null && !startsInCheckout(current));
  };
  return { options, prefersWorktree, initTarget, expected: () => project() !== null, reading: loaded.loading, refetch: loaded.refetch };
}
