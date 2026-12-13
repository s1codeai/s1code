import { openUrl } from "nsh";
import { currentThread, forgePage, openThread } from "../../store/selection";
import { LOCAL, rootOf, settingsIn } from "../../store/session";
import { openFileInWorkbench, openPullRequest } from "../../shared/panes";
import { fileTarget, threadTarget } from "./links";
import { openForgePage } from "../shell/navigation";
import { pullRequestFromUrl, pullRequestTarget, requestedPullRequest } from "../forge/targets";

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
    openWebLink(external);
    return;
  }
  const target = threadTarget(url, currentThread()?.envId ?? LOCAL);
  if (target) {
    openThread(target.threadId, target.envId);
    return;
  }
  const file = fileTarget(url, workspaceRoot());
  if (file) openFileInWorkbench(file.path, file.line);
}

export function openWebLink(href: string) {
  const external = externalWebLink(href);
  if (!external) return;
  const thread = forgePage() ? undefined : currentThread();
  const pr = pullRequestFromUrl(external);
  if (!thread && pr && (pr.host.toLowerCase() === "github.com" || pullRequestTarget(external))) {
    requestedPullRequest.set({ url: external });
    openForgePage("pullRequests");
    return;
  }
  if (thread && settingsIn(thread.envId).diff.pullRequestLinksOpenInApp) {
    const target = new URL(external);
    const linked = thread.pullRequests.find((pr) => {
      const source = externalWebLink(pr.url);
      if (!source) return false;
      const candidate = new URL(source);
      return candidate.host === target.host && candidate.pathname.toLowerCase() === target.pathname.toLowerCase();
    });
    if (linked) {
      openPullRequest(thread, linked);
      return;
    }
  }
  void openUrl(external);
}
