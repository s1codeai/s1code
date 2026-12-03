import { currentThread, openThread, projectOf } from "../../store/client";
import { openFileInWorkbench } from "../shell/state";
import { fileTarget, threadTarget } from "./links";

function workspaceRoot(): string | undefined {
  const thread = currentThread();
  if (!thread) return undefined;
  return projectOf(thread)?.workspaceRoot;
}

export function openLink(url: string) {
  const target = threadTarget(url);
  if (target) {
    openThread(target.threadId, target.envId);
    return;
  }
  const file = fileTarget(url, workspaceRoot());
  if (file) openFileInWorkbench(file.path, file.line);
}
