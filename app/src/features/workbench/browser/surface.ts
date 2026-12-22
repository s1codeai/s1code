import { batch, cleanup, computed, signal, untracked, type WebViewNavigation, type WebViewRef } from "nsh";
import { latest, watch } from "../../../lib/reactive";
import type { BrowserPane } from "../../../shared/panes";
import { report } from "../../../shared/feedback";
import { browserAddress, browserOptions, browserSnapshot, nativeSnapshots, personalBrowser, forwardPorts } from "../../../store/browser";
import { assetResource } from "../../../store/assets";
import { hasPermission, isOnline, LOCAL } from "../../../store/session";
import type { BrowserMapping, BrowserPoint, BrowserRect, FailureCode } from "../../../store/types";
import { externalWebLink } from "../../thread/open";
import { loopbackLink, mappedAddress, portOf } from "./forward";
import type { BrowserMark } from "./state";
import { logShownFailure } from "../../../lib/problems";

export type Size = { width: number; height: number };
export function fit(space: Size, viewport: Size, inset: number): BrowserRect {
  const scale = Math.max(0, Math.min((space.width - 2 * inset) / viewport.width, (space.height - 2 * inset) / viewport.height));
  const width = Math.round(viewport.width * scale);
  const height = Math.round(viewport.height * scale);
  return { x: Math.round((space.width - width) / 2), y: Math.round((space.height - height) / 2), width, height };
}

export function displayRect(rect: BrowserRect, size: Size, page: Size) {
  const x = size.width / page.width;
  const y = size.height / page.height;
  return { left: rect.x * x, top: rect.y * y, width: rect.width * x, height: rect.height * y };
}

export function relativeMark(mark: BrowserMark, page: Size & { document: number }, scroll?: BrowserPoint) {
  const { hit } = mark;
  if (!hit.rect || mark.document !== page.document) return;
  const dx = hit.scroll && scroll && !hit.fixed ? hit.scroll.x - scroll.x : 0;
  const dy = hit.scroll && scroll && !hit.fixed ? hit.scroll.y - scroll.y : 0;
  const x = hit.rect.x + dx;
  const y = hit.rect.y + dy;
  if (x >= page.width || y >= page.height || x + hit.rect.width <= 0 || y + hit.rect.height <= 0) return;
  return { ...hit.rect, x, y, point: { x: mark.point.x + dx, y: mark.point.y + dy } };
}

export type BrowserLog = { kind: "error" | "console" | "network" | "warning"; text: string };
export type BrowserPage = WebViewNavigation & Size & {
  document: number;
  appearance: import("../../../store/types").BrowserAppearance;
  viewport: import("../../../store/types").BrowserViewport;
  zoom: number;
};

export function sameDocument(address: string | undefined, current: WebViewNavigation, message: object): WebViewNavigation | undefined {
  if (!address || current.loading || !("url" in message) || typeof message.url !== "string" || message.url.length > 8192) return;
  const url = externalWebLink(message.url);
  if (!url || new URL(url).origin !== new URL(address).origin) return;
  return {
    url, loading: false,
    title: "title" in message && typeof message.title === "string" ? message.title.slice(0, 256) : current.title,
    canGoBack: "back" in message && typeof message.back === "boolean" ? message.back : current.canGoBack,
    canGoForward: "forward" in message && typeof message.forward === "boolean" ? message.forward : current.canGoForward,
  };
}

const changedPorts = (mappings: BrowserMapping[]) => Object.fromEntries(
  mappings.filter(({ remote, local }) => remote !== local).map(({ remote, local }) => [remote, local]),
);

type PageSource = { url: string; routes: Record<string, number> | null };
export function pageSource(address: string, mappings: BrowserMapping[] | null, previous?: PageSource) {
  const url = mappings ? mappedAddress(address, mappings) : address;
  if (!url) return;
  if (previous?.url === url && !!previous.routes === !!mappings) return previous;
  return { url, routes: mappings ? changedPorts(mappings) : null };
}

export function crop(rect: BrowserRect, viewport: Size): BrowserRect {
  const left = Math.max(0, rect.x - 6);
  const top = Math.max(0, rect.y - 6);
  const width = Math.min(viewport.width, rect.x + rect.width + 6) - left;
  const height = Math.min(viewport.height, rect.y + rect.height + 6) - top;
  return { x: left / viewport.width, y: top / viewport.height, width: width / viewport.width, height: height / viewport.height };
}

export function browserFeed(pane: BrowserPane) {
  const { envId } = pane;
  const settings = untracked(personalBrowser);
  const page = signal<BrowserPage>({
    ...untracked(pane.location), document: 0, loading: false, width: 0, height: 0, canGoBack: false, canGoForward: false,
    appearance: settings.appearance, viewport: settings.viewport, zoom: settings.zoom,
  });
  const patch = (value: Partial<BrowserPage>) => page.update((old) => ({ ...old, ...value }));
  const source = signal<PageSource>();
  const view = signal<WebViewRef>();
  const scroll = signal<BrowserPoint>();
  const logs = signal<BrowserLog[]>([]);
  const issue = signal<FailureCode>();
  const remote = (address: string) => envId !== LOCAL && !!address && loopbackLink(address);
  const online = () => !remote(page().url) || isOnline(envId);
  const address = signal(untracked(pane.location).url);
  const route = computed(() => {
    if (!remote(address())) return 0;
    if (!isOnline(envId)) return "disconnected";
    return hasPermission(envId, "previewForward") ? portOf(new URL(address())) : "insufficientScope";
  });
  const forwarded = signal<{ port: number; mappings: BrowserMapping[] }>();
  const mappings = computed(() => {
    const active = forwarded();
    return active?.port === route() ? active.mappings : [];
  });
  const routes = computed(() => remote(page().url) ? changedPorts(mappings()) : null);
  const physical = () => remote(page().url) ? mappedAddress(page().url, mappings()) : page().url;
  const load = (url: string, retry = false) => {
    const next = pageSource(url, remote(url) ? mappings() : null, source());
    if (!next || (next === source() && !retry)) return;
    issue.set(undefined);
    patch({ loading: true });
    if (next === source()) view()?.load({ src: next.url });
    else source.set(next);
  };
  watch(route, (requested) => {
    if (requested === "disconnected" || requested === "insufficientScope") {
      issue.set(requested);
      return;
    }
    if (!requested) {
      forwarded.set(undefined);
      return;
    }
    if (forwarded()?.port !== requested) forwarded.set(undefined);
    return forwardPorts(envId, requested, (ports) => {
      if (route() !== requested) return;
      if (ports.error) {
        issue.set(ports.error);
        return;
      }
      const before = physical();
      forwarded.set({ port: requested, mappings: ports.mappings });
      const next = physical();
      if (!next) return issue.set("browserFailed");
      if (issue() === "disconnected" || issue() === "insufficientScope") issue.set(undefined);
      if (!source() || before !== next) load(page().url);
    });
  });
  watch(address, (url) => {
    if (remote(url) && !mappedAddress(url, mappings())) source.set(undefined);
    else load(url);
  });
  const navigate = (text: string) => {
    const url = browserAddress(text);
    if (!url) return report({ ok: false, code: "browserBlocked" });
    if (address() === url) return load(url, true);
    batch(() => {
      pane.location.set({ url, title: "" });
      patch({ url, title: "", loading: true });
      address.set(url);
    });
  };
  const asset = pane.asset ? assetResource(() => pane.asset ?? null) : undefined;
  if (asset) {
    let entry = untracked(pane.location).url;
    watch(asset.value, (value) => {
      if (page().url !== entry) return;
      if (value === null) return issue.set("browserFailed");
      if (!value || value.hostUrl === entry) return;
      entry = value.hostUrl;
      navigate(entry);
    });
  }
  const activeAsset = () => asset?.value()?.hostUrl === page().url ? pane.asset : undefined;
  const update = (nav: WebViewNavigation) => {
    const url = externalWebLink(nav.url);
    if (!url) return;
    const logical = remote(url) ? mappedAddress(url, mappings(), true) : url;
    if (!logical) return issue.set("browserBlocked");
    const title = nav.title.slice(0, 256);
    batch(() => {
      if (!nav.loading && online() && issue() !== "insufficientScope") issue.set(undefined);
      pane.location.set({ url: logical, title });
      patch({ ...nav, url: logical, title });
    });
  };
  const start = (nav: WebViewNavigation) => {
    logs.set([]);
    scroll.set(undefined);
    patch({ document: page().document + 1, loading: true });
    update(nav);
  };
  const ready = () => !!source() && !page().loading && !issue();
  const target = () => ({ envId, threadId: pane.threadId, tabId: pane.tabId });
  const inject = (method: "update" | "style" | "logs" | "capture", ...args: unknown[]) =>
    view()?.injectJavaScript("window.__s1Panel?." + method + "(..." + JSON.stringify(args) + ")");
  const refresh = () => {
    if (asset && !asset.value()) asset.retry();
    else if (page().loading && !issue()) view()?.stopLoading();
    else if (issue()) load(page().url, true);
    else view()?.reload();
  };
  const lifetime = latest();
  const current = lifetime();
  cleanup(() => lifetime());
  const capture = async (rect: BrowserRect = { x: 0, y: 0, width: 1, height: 1 }) => {
    const web = view();
    const document = page().document;
    if (!web || !nativeSnapshots || !ready() || !current()) return;
    const valid = () => current() && document === page().document && web === view();
    try {
      await web.evaluate("window.__s1Panel?.capture(true);true", { timeout: 1500 });
      if (valid()) {
        const data = await browserSnapshot(web, rect);
        if (valid() && data?.length) return data;
      }
    } catch (error) {
      if (valid()) logShownFailure("Browser snapshot failed", error);
    } finally {
      if (valid()) inject("capture", false);
    }
  };
  const configure = async (zoom: number, appearance: BrowserPage["appearance"], hardReload = false) => {
    const web = view();
    if (!web) return;
    if (nativeSnapshots && await browserOptions(web, zoom, appearance, hardReload)) return;
    if (!current() || web !== view()) return;
    if (hardReload) web.reload();
    else inject("style", zoom, appearance);
  };
  return { pane, page, patch, source, activeAsset, view, routes, physical, inject, logs, scroll, issue, ready, target, configure, capture,
    navigate, refresh, start, update, online, allow: () => isOnline(envId) };
}

export type BrowserFeed = ReturnType<typeof browserFeed>;
