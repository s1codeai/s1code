import { openUrl, type Modifiers } from "nsh";
import { t } from "nsh/i18n";
import { report } from "../../shared/feedback";
import type { ThreadView } from "../../store/types";
import { openRecentBrowser, browserBlocked } from "../workbench/browser/state";
import { currentThread, forgePage, openThread } from "../../store/selection";
import { LOCAL, rootOf, settingsIn } from "../../store/session";
import { openFileInWorkbench, openIssue, openPullRequest } from "../../shared/panes";
import { fileTarget, localAddress, threadTarget } from "./links";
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
    const url = new URL(href.startsWith("//") ? `https:${href}` : localAddress(href) ?? href);
    return (url.protocol === "https:" || url.protocol === "http:") && !url.username && !url.password ? url.href : undefined;
  } catch {
    return undefined;
  }
}

export function openLink(url: string, modifiers?: Modifiers, source?: ThreadView) {
  const external = externalWebLink(url);
  if (external) {
    openWebLink(external, modifiers, source ?? currentThread());
    return;
  }
  const target = threadTarget(url, source?.envId ?? currentThread()?.envId ?? LOCAL);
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

export function loopbackLink(address: string) {
  const hostname = new URL(address).hostname.toLowerCase().replace(/\.$/, "");
  return hostname === "localhost" || hostname.endsWith(".localhost") || /^127\.[\d.]+$/.test(hostname)
    || hostname === "0.0.0.0" || hostname === "[::1]" || hostname === "[::]" || /^\[::ffff:7f[\da-f]{2}:[\da-f]{1,4}\]$/.test(hostname);
}

export function openWebLink(href: string, modifiers?: Modifiers, source?: ThreadView) {
  const external = externalWebLink(href);
  if (!external) return;
  const thread = forgePage() ? undefined : source ?? currentThread();
  const remoteLoopback = thread && thread.envId !== LOCAL && loopbackLink(external);
  if ((modifiers?.platform || modifiers?.control) && !remoteLoopback) {
    void openUrl(external);
    return;
  }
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
  if (thread && (remoteLoopback || (source && settingsIn(thread.envId).browser.linkTarget === "app"))) {
    const blocked = browserBlocked(thread);
    if (!blocked && !thread.archived) {
      void openRecentBrowser(thread, external);
      return;
    }
    if (remoteLoopback) return report({ ok: false }, () => blocked ?? t("crew.archived"));
  }
  void openUrl(external);
}
