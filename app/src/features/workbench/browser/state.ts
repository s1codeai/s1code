import { computed, signal, untracked, windowSize } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../../lib/reactive";
import { askConfirm } from "../../../shared/confirm";
import { report, reportAsync } from "../../../shared/feedback";
import { workbenchWidthValue } from "../../../shared/layout";
import {
  activeWorkbenchPane, browserPane, putBrowserPane, recentPaneIds, removePanes, startWorkbenchPane, workbenchActiveId, workbenchOpen,
  workbenchOwner, workbenchPanes, type BrowserPane, type WorkbenchPane,
} from "../../../shared/panes";
import { browserClose, browserList, browserOpen, listenBrowser, supportsBrowser } from "../../../store/browser";
import { currentThread } from "../../../store/selection";
import { isOnline, settingsIn, threadKey } from "../../../store/session";
import type { BrowserHit, BrowserPageView, BrowserPoint, ThreadRef } from "../../../store/types";

export type BrowserMark = {
  id: string;
  hit: BrowserHit;
  point: BrowserPoint;
  document: number;
  offset: number;
  tint: number;
};
export type BrowserNote = { marks: BrowserMark[]; text: string };
export type BrowserDraft = { pending: BrowserNote[]; edit?: BrowserNote & { index?: number }; batch: boolean; picking: boolean };
const drafts = signal(new Map<string, BrowserDraft>());
export const noteDraft = (id: string): BrowserDraft => drafts().get(id) ?? { pending: [], batch: false, picking: false };
export function changeDraft(id: string, change: Partial<BrowserDraft>) {
  drafts.update((existing) => new Map(existing).set(id, { ...noteDraft(id), ...change }));
}
function discardDraft(id: string) {
  drafts.update((existing) => {
    const next = new Map(existing);
    next.delete(id);
    return next;
  });
}

const pages = signal(new Map<string, BrowserPageView>());
let watched: { key: string; tabs: BrowserPageView[] } | undefined;
const hiddenPreview = signal<string | null>(null);
const floating = signal<BrowserPane | null>(null);
export const browserPage = (pane: BrowserPane) => pages().get(pane.id);
const browserAddress = (pane: BrowserPane) => pane.tabId === null ? pane.address : browserPage(pane)?.url;
export const browserLabel = (pane: BrowserPane) => {
  const page = browserPage(pane);
  return page?.title || browserAddress(pane) || t("browser.title");
};

export function paneFor(pane: WorkbenchPane | null): BrowserPane | null {
  return pane?.kind === "browser" ? pane : null;
}

export function browserBlocked(thread: ThreadRef) {
  if (!isOnline(thread.envId)) return t("failure.disconnected");
  if (!supportsBrowser(thread.envId)) return t("browser.unsupported");
  return null;
}

function learn(ref: ThreadRef, page: BrowserPageView): BrowserPane {
  const pane = browserPane(ref, page.tabId);
  pages.update((existing) => new Map(existing).set(pane.id, page));
  return pane;
}

function mergeTabs(ref: ThreadRef, tabs: BrowserPageView[], show?: string | null) {
  const here = threadKey(ref);
  if (workbenchOwner() !== here) return;
  const next = new Map(pages());
  const live = new Set<string>();
  for (const page of tabs) {
    if (page.threadId !== ref.threadId) continue;
    const pane = browserPane(ref, page.tabId);
    live.add(pane.id);
    next.set(pane.id, page);
  }
  for (const [id, page] of next) {
    if (page.threadId === ref.threadId && id === browserPane(ref, page.tabId).id && !live.has(id)) next.delete(id);
  }
  pages.set(next);
  const target = tabs.find((tab) => tab.tabId === show);
  if (target) {
    const pane = browserPane(ref, target.tabId);
    const mini = settingsIn(ref.envId).browser.floatingPreview && !workbenchOpen();
    putBrowserPane(pane, !mini);
    if (mini) {
      hiddenPreview.set(null);
      floating.set(pane);
    }
  }
}

export function trackBrowser() {
  watch(computed(() => {
    const thread = currentThread();
    return thread && !thread.archived && !browserBlocked(thread) ? threadKey(thread) : null;
  }), (key) => {
    const thread = currentThread();
    if (!thread || !key) return;
    const ref = { envId: thread.envId, threadId: thread.threadId };
    const stop = listenBrowser(ref, null, (update) => {
      if (update.error) watched = undefined;
      if (update.tabs) {
        watched = { key, tabs: update.tabs };
        mergeTabs(ref, update.tabs, update.show);
      }
      if (update.error && update.error !== "disconnected") report({ ok: false, code: update.error });
    });
    return () => {
      watched = undefined;
      stop?.();
    };
  });
  watch(workbenchOwner, () => {
    floating.set(null);
    hiddenPreview.set(null);
  });
  watch(workbenchOpen, (open) => {
    if (open) {
      floating.set(null);
      hiddenPreview.set(null);
    }
  });
}

export function floatingPane() {
  if (workbenchOpen()) return null;
  const selected = workbenchPanes().find((pane) => pane.id === workbenchActiveId());
  const pane = floating() ?? paneFor(selected ?? null);
  if (!pane || hiddenPreview() === pane.id || !settingsIn(pane.envId).browser.floatingPreview) return null;
  return browserPage(pane)?.url ? pane : null;
}

export const dismissPreview = (id: string) => hiddenPreview.set(id);

export function showBrowser(pane: BrowserPane) {
  putBrowserPane(pane, true);
}

async function launch(ref: ThreadRef, address: string, reuse: boolean, profile?: string) {
  const owner = workbenchOwner();
  if (!owner) return;
  if (reuse) {
    const existing = workbenchPanes().flatMap((pane) =>
      pane.kind === "browser" && threadKey(pane) === threadKey(ref) && (!pane.tabId || browserPage(pane)) ? [pane] : []);
    const latest = recentPaneIds().map((id) => existing.find((pane) => pane.id === id)).find(Boolean);
    const found = address ? existing.find((pane) => browserAddress(pane) === address) : latest ?? existing[0];
    if (found) return showBrowser(found);
  }
  const submitted = signal<string>();
  const opening = startWorkbenchPane(owner, { kind: "browser", envId: ref.envId, threadId: ref.threadId, tabId: null, address, submitted });
  if (reuse) {
    const list = watched?.key === threadKey(ref) ? watched : await browserList(ref);
    if (!opening.present()) return;
    if ("error" in list && list.error) {
      opening.finish();
      return report({ ok: false, code: list.error });
    }
    const tabs = list.tabs?.filter((page) => page.threadId === ref.threadId) ?? [];
    const live = tabs.findLast((page) => !address || page.url === address);
    if (live) {
      if (list !== watched) mergeTabs(ref, tabs);
      opening.finish({ ...learn(ref, live), submitted }, tabs.map((page) => browserPane(ref, page.tabId)));
      return;
    }
  }
  const result = await browserOpen(ref, address, workbenchWidthValue(true), Math.max(240, windowSize().height - 80), profile);
  if (result.error || !result.page) {
    if (opening.finish()) report({ ok: false, code: result.error ?? "internal" });
    return;
  }
  if (!opening.present()) {
    void reportAsync(browserClose(ref, result.page.tabId));
    return;
  }
  opening.finish({ ...learn(ref, result.page), submitted });
}

export function newBrowser(ref: ThreadRef, address = "", profile?: string) {
  return launch(ref, address, false, profile);
}

export function openRecentBrowser(ref: ThreadRef, address = "") {
  return launch(ref, address, true);
}

export function browserEscape() {
  const pane = paneFor(activeWorkbenchPane());
  if (!pane) return false;
  const draft = noteDraft(pane.id);
  if (draft.edit) changeDraft(pane.id, { edit: undefined });
  else if (draft.picking) changeDraft(pane.id, { picking: false });
  else return false;
  return true;
}

export function annotateCurrent() {
  const pane = paneFor(activeWorkbenchPane());
  if (!pane?.tabId) return;
  const draft = noteDraft(pane.id);
  if (draft.edit) changeDraft(pane.id, { edit: undefined });
  else changeDraft(pane.id, { picking: !draft.picking });
}

export async function closeBrowsers(panes: BrowserPane[]) {
  const pending = panes.find((pane) => {
    const draft = noteDraft(pane.id);
    return !!draft.edit || !!draft.pending.length || browserPage(pane)?.recording;
  });
  if (pending && !await askConfirm({
    title: t("browser.confirmClose"),
    body: t("browser.confirmCloseHint"),
    target: { icon: "web", name: browserLabel(pending) },
    action: t("workbench.close"),
    destructive: true,
  })) return false;
  for (const pane of panes) {
    if (!pane.tabId) continue;
    const result = await browserClose(pane, pane.tabId);
    if (!result.ok && result.code !== "browserClosed") {
      report(result);
      return false;
    }
    discardDraft(pane.id);
    if (untracked(floating)?.id === pane.id) floating.set(null);
  }
  return true;
}

export async function closePaneGroup(kind: "others" | "right" | "all", anchor: string) {
  const owner = workbenchOwner();
  const panes = workbenchPanes();
  const index = panes.findIndex((pane) => pane.id === anchor);
  if (index < 0) return;
  const targets = kind === "right" ? panes.slice(index + 1) : panes.filter((pane) => kind === "all" || pane.id !== anchor);
  const browsers = targets.flatMap((pane) => pane.kind === "browser" ? [pane] : []);
  if (browsers.length && !await closeBrowsers(browsers)) return;
  if (owner === workbenchOwner()) removePanes(new Set(targets.map((pane) => pane.id)));
}
