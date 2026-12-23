import { previewLinkedThread } from "../environments/linkedView";
import { loopbackLink, openExternal } from "../workbench/browser/forward";
import { nativeBrowser, personalBrowser } from "../../store/browser";
import type { Modifiers } from "nsh";
import { t } from "nsh/i18n";
import { report } from "../../shared/feedback";
import type { ThreadView } from "../../store/types";
import { openRecentBrowser, browserBlocked } from "../workbench/browser/state";
import { currentThread, forgePage, openThread } from "../../store/selection";
import { diffPrefs } from "../../shared/diffPrefs";
import { LOCAL, rootOf } from "../../store/session";
import { openFile } from "./openFile";
import type { ResultHost } from "../../ui/Result";
import { openIssue, openPullRequest } from "../../shared/panes";
import { fileTarget, localAddress, threadTarget } from "./links";
import { openForgePage } from "../shell/navigation";
import { requestedReview, reviewReference, reviewTarget } from "../forge/targets";

export function externalWebLink(href: string | null | undefined): string | undefined {
  if (!href) return undefined;
  try {
    const url = new URL(href.startsWith("//") ? `https:${href}` : localAddress(href) ?? href);
    return (url.protocol === "https:" || url.protocol === "http:") && !url.username && !url.password ? url.href : undefined;
  } catch {
    return undefined;
  }
}

export function openLink(url: string, modifiers?: Modifiers, source?: ThreadView, host: ResultHost | null = null) {
  const external = externalWebLink(url);
  if (external) {
    openWebLink(external, modifiers, source ?? currentThread());
    return;
  }
  const from = source?.envId ?? currentThread()?.envId ?? LOCAL;
  const target = threadTarget(url, from);
  if (target) {
    if (previewLinkedThread(from, target.envId, target.threadId)) return;
    openThread(target.threadId, target.envId);
    return;
  }
  const thread = source ?? currentThread();
  const file = fileTarget(url, rootOf(thread));
  if (file && thread) openFile({
    host, testID: "file-link",
    subject: { kind: "workspace", envId: thread.envId, threadId: thread.threadId, ...file },
  });
}

function sameTarget(source: string, target: string): boolean {
  const link = externalWebLink(source);
  if (!link) return false;
  const a = new URL(link);
  const b = new URL(target);
  return a.host === b.host && a.pathname.replace(/\/+$/, "").toLowerCase() === b.pathname.replace(/\/+$/, "").toLowerCase();
}

export function openWebLink(href: string, modifiers?: Modifiers, source?: ThreadView) {
  const external = externalWebLink(href);
  if (!external) return;
  const thread = forgePage() ? undefined : source ?? currentThread();
  const remoteLoopback = thread && thread.envId !== LOCAL && loopbackLink(external);
  if (modifiers?.platform || modifiers?.control) {
    void openExternal(external, thread);
    return;
  }
  const review = thread ? undefined : reviewReference(external);
  if (review && (review.reference.host.toLowerCase() === "github.com" || reviewTarget(external))) {
    requestedReview.set({ url: external });
    openForgePage(forgePage() ?? "all");
    return;
  }
  const issue = thread?.issues.find((entry) => sameTarget(entry.url, external));
  if (thread && issue) {
    openIssue(thread, issue);
    return;
  }
  if (thread && diffPrefs().pullRequestLinksOpenInApp) {
    const linked = thread.pullRequests.find((pr) => sameTarget(pr.url, external));
    if (linked) {
      openPullRequest(thread, linked);
      return;
    }
  }
  if (thread && nativeBrowser && (remoteLoopback || source) && personalBrowser().linkTarget === "app") {
    const blocked = browserBlocked(thread);
    if (!blocked && !thread.archived) {
      void openRecentBrowser(thread, external);
      return;
    }
    if (remoteLoopback) return report({ ok: false }, () => blocked ?? t("crew.archived"));
  }
  void openExternal(external, thread);
}
