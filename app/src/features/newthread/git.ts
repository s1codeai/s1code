import { resource } from "nsh";
import { newThreadProject } from "../../store/selection";
import { isLive, isOnline, isScratch, projectKey, settingsIn } from "../../store/session";
import { projectWorktreeOptions } from "../../store/threads";
import { gitInfoRevision, type GitInitTarget } from "../workbench/git";
import { pendingClone } from "./CloneProgress";

export function createNewThreadGitOptions(active = () => true) {
  const project = () => {
    const current = newThreadProject();
    return active() && isLive() && current && !isScratch(current) && !pendingClone(current) ? current : null;
  };
  const loaded = resource(() => {
    const current = project();
    if (current) settingsIn(current.envId);
    return {
      project: current && isOnline(current.envId) ? current : null,
      revision: gitInfoRevision(),
    };
  }, async ({ project }) => {
    if (!project) return null;
    return {
      key: projectKey(project),
      options: await projectWorktreeOptions(project).then((value) => value ?? null, () => null),
    };
  });
  const options = () => {
    const found = loaded();
    const current = project();
    return !loaded.loading() && current && found?.key === projectKey(current) ? found.options : undefined;
  };
  const initTarget = (): GitInitTarget | undefined => {
    const current = project();
    return current && isOnline(current.envId) && options()?.repository === false
      ? { envId: current.envId, cwd: current.workspaceRoot }
      : undefined;
  };
  return { options, initTarget, expected: () => project() !== null, loading: loaded.loading, refetch: loaded.refetch };
}
