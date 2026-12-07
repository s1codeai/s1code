import { openUrl } from "nsh";
import { currentThread, openThread } from "../../store/selection";
import { rootOf } from "../../store/session";
import { openFileInWorkbench } from "../../shared/panes";
import { fileTarget, threadTarget } from "./links";

function workspaceRoot(): string | undefined {
  const thread = currentThread();
  if (!thread) return undefined;
  return rootOf(thread);
}

export function externalWebLink(href: string | null | undefined): string | undefined {
  if (!href) return undefined;
  try {
    const url = new URL(href.startsWith("//") ? `https:${href}` : href);
    return url.protocol === "https:" || url.protocol === "http:" ? url.href : undefined;
  } catch {
    return undefined;
  }
}

export function openLink(url: string) {
  const external = externalWebLink(url);
  if (external) {
    void openUrl(external);
    return;
  }
  const target = threadTarget(url);
  if (target) {
    openThread(target.threadId, target.envId);
    return;
  }
  const file = fileTarget(url, workspaceRoot());
  if (file) openFileInWorkbench(file.path, file.line);
}
