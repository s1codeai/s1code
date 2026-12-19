import { computed, signal, untracked } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../../lib/reactive";
import { askConfirm } from "../../../shared/confirm";
import { report } from "../../../shared/feedback";
import { setSettingsOpen } from "../../../shared/dialogs";
import {
  activeSideChat, activeWorkbenchPane, browserPane, putBrowserPane, recentPaneIds, workbenchActiveId, workbenchOpen,
  workbenchOwner, workbenchPanes, type BrowserPane, type WorkbenchPane,
} from "../../../shared/panes";
import { browserAddress, personalBrowser, listenBrowser, nativeBrowser } from "../../../store/browser";
import { sideFeed } from "../../../store/feed";
import { currentThread } from "../../../store/selection";
import { environmentOf, hasPermission, isOnline, LOCAL, threadKey } from "../../../store/session";
import type { BrowserHit, BrowserPoint, ThreadRef } from "../../../store/types";
import { showToast } from "../../../ui/Toast";
import { setSettingsTarget } from "../../environments/target";
import { openSetting } from "../../settings/navigation";
import { releaseExternalPorts } from "./forward";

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

const hiddenPreview = signal<string | null>(null);
const floating = signal<BrowserPane | null>(null);
export const browserPage = (pane: BrowserPane) => pane.location();
export const browserLabel = (pane: BrowserPane) => pane.location().title || pane.location().url || t("browser.title");

export function paneFor(pane: WorkbenchPane | null): BrowserPane | null {
  return pane?.kind === "browser" ? pane : null;
}

export function browserBlocked(thread: ThreadRef) {
  if (!nativeBrowser) return t("browser.desktopOnly");
  if (thread.envId !== LOCAL && !isOnline(thread.envId)) return t("failure.disconnected");
  return null;
}

export function browserSettings(envId: string) {
  setSettingsTarget(envId);
  openSetting("browser");
  setSettingsOpen(true);
}

function watchPreviews(selected: typeof currentThread, owner: () => string | null) {
  const eligible = computed(() => {
    const thread = selected();
    if (!thread || thread.archived || !hasPermission(thread.envId, "operate")) return null;
    if (thread.envId !== LOCAL && !environmentOf(thread.envId)?.permissions?.hostBrowser) return null;
    return threadKey(thread) === owner() ? threadKey(thread) : null;
  });
  watch(eligible, (key) => {
    const thread = selected();
    if (!thread || !key) return;
    return listenBrowser(thread, (notice) => {
      if (eligible() !== key) return;
      if (notice.unavailable) {
        showToast(() => t("browser.unavailable"), {
          key: "agent-browser", tone: "error",
          action: { label: () => t("browser.settings"), onPress: () => browserSettings(thread.envId) },
        });
      }
      if (notice.show) launch(thread, notice.show, false, false, personalBrowser().floatingPreview && !workbenchOpen());
    });
  });
}

export function trackBrowser() {
  if (!nativeBrowser) return;
  watchPreviews(currentThread, workbenchOwner);
  watchPreviews(sideFeed.thread, () => {
    const side = activeSideChat();
    return side && threadKey(side) !== workbenchOwner() ? threadKey(side) : null;
  });
  watch(workbenchOwner, () => {
    floating.set(null);
    hiddenPreview.set(null);
    return releaseExternalPorts;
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
  if (!pane || hiddenPreview() === pane.id || !personalBrowser().floatingPreview) return null;
  return browserPage(pane).url ? pane : null;
}

export const dismissPreview = (id: string) => hiddenPreview.set(id);

export function showBrowser(pane: BrowserPane) {
  putBrowserPane(pane, true);
}

function launch(ref: ThreadRef, address: string, reuse: boolean, incognito = false, mini = false) {
  if (!nativeBrowser || !workbenchOwner()) return;
  const url = address ? browserAddress(address) : "";
  if (url == null) return report({ ok: false, code: "browserBlocked" });
  if (reuse) {
    const existing = workbenchPanes().flatMap((pane) =>
      pane.kind === "browser" && threadKey(pane) === threadKey(ref) ? [pane] : []);
    const latest = recentPaneIds().map((id) => existing.find((pane) => pane.id === id)).find(Boolean);
    const found = url ? existing.find((pane) => pane.location().url === url) : latest ?? existing[0];
    if (found) return showBrowser(found);
  }
  const pane = browserPane(ref, url, incognito);
  putBrowserPane(pane, !mini);
  if (mini) {
    hiddenPreview.set(null);
    floating.set(pane);
  }
}

export function newBrowser(ref: ThreadRef, address = "", incognito = false) {
  launch(ref, address, false, incognito);
}

export function openRecentBrowser(ref: ThreadRef, address = "") {
  launch(ref, address, true);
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
    return !!draft.edit || !!draft.pending.length;
  });
  if (pending && !await askConfirm({
    title: t("browser.confirmClose"),
    body: t("browser.confirmCloseHint"),
    target: { icon: "web", name: browserLabel(pending) },
    action: t("workbench.close"),
    destructive: true,
  })) return false;
  for (const pane of panes) {
    discardDraft(pane.id);
    if (untracked(floating)?.id === pane.id) floating.set(null);
  }
  return true;
}
