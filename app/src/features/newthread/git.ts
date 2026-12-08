import { resource } from "nsh";
import { newThreadProject } from "../../store/selection";
import { isLive, isOnline, isScratch } from "../../store/session";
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
    return {
      project: current && isOnline(current.envId) ? current : null,
      revision: gitInfoRevision(),
    };
  }, async ({ project }) => {
    if (!project) return null;
    return {
      projectId: project.projectId,
      options: await projectWorktreeOptions(project).then((value) => value ?? null, () => null),
    };
  });
  const options = () => {
    const found = loaded();
    return !loaded.loading() && found?.projectId === project()?.projectId ? found?.options : undefined;
  };
  const initTarget = (): GitInitTarget | undefined => {
    const current = project();
    return current && isOnline(current.envId) && options()?.repository === false
      ? { envId: current.envId, cwd: current.workspaceRoot }
      : undefined;
  };
  return { options, initTarget, expected: () => project() !== null, refetch: loaded.refetch };
}
