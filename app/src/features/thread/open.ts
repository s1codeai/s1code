import { openUrl } from "nsh";
import { currentThread, forgePage, openThread } from "../../store/selection";
import { LOCAL, rootOf, settingsIn } from "../../store/session";
import { openFileInWorkbench, openIssue, openPullRequest } from "../../shared/panes";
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

function sameTarget(source: string, target: string): boolean {
  const link = externalWebLink(source);
  if (!link) return false;
  const a = new URL(link);
  const b = new URL(target);
  return a.host === b.host && a.pathname.replace(/\/+$/, "").toLowerCase() === b.pathname.replace(/\/+$/, "").toLowerCase();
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
  const issue = thread?.issues.find((entry) => sameTarget(entry.url, external));
  if (thread && issue) {
    openIssue(thread, issue);
    return;
  }
  if (thread && settingsIn(thread.envId).diff.pullRequestLinksOpenInApp) {
    const linked = thread.pullRequests.find((pr) => sameTarget(pr.url, external));
    if (linked) {
      openPullRequest(thread, linked);
      return;
    }
  }
  void openUrl(external);
}
