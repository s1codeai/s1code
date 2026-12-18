import { batch, cleanup, computed, signal, type Accessor, type Modifiers } from "nsh";
import { watch } from "../../../lib/reactive";
import { pending } from "../../../lib/timers";
import type { BrowserPane } from "../../../shared/panes";
import { browserAct, browserPixelRatio, browserTarget, listenBrowser, supportsBrowser, type BrowserAction } from "../../../store/browser";
import { isOnline } from "../../../store/session";
import type { BrowserPageView, BrowserPoint, BrowserRect, FailureCode } from "../../../store/types";
import { report } from "../../../shared/feedback";
import { browserPage, noteDraft, type BrowserMark } from "./state";

export type Size = { width: number; height: number };
export function fit(space: Size, viewport: Size, inset: number): BrowserRect {
  const scale = Math.max(0, Math.min((space.width - 2 * inset) / viewport.width, (space.height - 2 * inset) / viewport.height));
  const width = Math.round(viewport.width * scale);
  const height = Math.round(viewport.height * scale);
  return { x: Math.round((space.width - width) / 2), y: Math.round((space.height - height) / 2), width, height };
}

export function pagePoint(point: BrowserPoint, size: Size, page: Size): BrowserPoint {
  const mapped = (value: number, from: number, to: number) => Math.max(0, Math.min(to - 1, value * to / Math.max(from, 1)));
  return { x: mapped(point.x, size.width, page.width), y: mapped(point.y, size.height, page.height) };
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

export const modifierMask = (keys?: Modifiers) =>
  (keys?.alt ? 1 : 0) | (keys?.control ? 2 : 0) | (keys?.platform ? 4 : 0) | (keys?.shift ? 8 : 0);

export function browserFeed(pane: Accessor<BrowserPane>) {
  const { envId } = pane();
  const meta = signal<BrowserPageView | undefined>(browserPage(pane()));
  const issue = signal<FailureCode | undefined>(undefined);
  const pointer = signal<BrowserPoint | undefined>(undefined);
  const active = signal(false);
  const fitting = signal(false);
  const stamp = signal<number | undefined>(undefined);
  const frame = signal<string | undefined>(undefined);
  const shown = signal<string | undefined>(undefined);
  const present = pending();
  const fade = pending();
  let drawing: string | undefined;
  const scroll = signal<BrowserPoint | undefined>(undefined);
  let queued: { picture: Uint8Array; document: number; scroll?: BrowserPoint } | undefined;
  let loading: { document: number; scroll?: BrowserPoint } | undefined;
  const locked = computed(() => !!noteDraft(pane().id).edit && !!shown() && stamp() === meta()?.document);
  const draw = () => {
    if (drawing || !queued || locked()) return;
    const { picture, document, scroll } = queued;
    queued = undefined;
    loading = { document, scroll };
    drawing = URL.createObjectURL(new Blob([picture], { type: "image/jpeg" }));
    frame.set(drawing);
  };
  watch(locked, (editing) => {
    if (!editing && queued && !drawing) present.frame(draw);
  });
  const loaded = () => {
    if (!drawing) return;
    const previous = shown();
    batch(() => {
      shown.set(drawing);
      stamp.set(loading?.document);
      scroll.set(loading?.scroll);
    });
    drawing = undefined;
    if (previous) URL.revokeObjectURL(previous);
    if (queued) present.frame(draw);
  };
  const failed = () => {
    if (!drawing) return;
    URL.revokeObjectURL(drawing);
    drawing = undefined;
    frame.set(shown());
    issue.set("browserFailed");
  };
  const online = computed(() => isOnline(envId) && supportsBrowser(envId));
  const address = pane().submitted ?? signal<string>();
  watch(computed(() => online() ? pane().tabId : null), (tabId) => {
    active.set(false);
    if (!tabId) {
      if (!online()) address.set(undefined);
      return;
    }
    issue.set(undefined);
    meta.set(browserPage(pane()));
    return listenBrowser(pane(), tabId, (update) => {
      if (update.error) {
        address.set(undefined);
        issue.set(update.error);
        active.set(false);
        return;
      }
      if (update.page) {
        const next = update.page;
        batch(() => {
          meta.set(next);
          if (next.closed) issue.set("browserClosed");
          active.set(!next.closed);
          if (next.owner !== "agent") pointer.set(undefined);
        });
      }
      const current = meta();
      if (update.picture && current) {
        queued = { picture: update.picture, document: current.document, scroll: update.scroll ?? undefined };
        if (!present.waiting()) draw();
      }
      if (update.pointer) {
        pointer.set(update.pointer);
        fade.after(1600, () => pointer.set(undefined));
      }
    });
  });
  cleanup(() => {
    if (drawing) URL.revokeObjectURL(drawing);
    const visible = shown();
    if (visible) URL.revokeObjectURL(visible);
    queued = undefined;
  });
  const page = () => meta();
  const target = () => {
    const p = page();
    return p && active() && online() ? browserTarget(envId, p) : undefined;
  };
  const canNavigate = () => online() && !issue() && (!page() || page()?.owner === "available" || page()?.owner === "you");
  const allow = () => active() && canNavigate();
  const ready = () => allow() && !fitting() && !!shown() && stamp() === page()?.document;
  const run = async (action: BrowserAction, quiet = false) => {
    const dest = target();
    if (!dest) return;
    const result = await browserAct(dest, action);
    const code = result.error;
    if (code && !(quiet && (code === "browserStale" || code === "browserControlled" || code === "disconnected"))) report({ ok: false, code });
    return result;
  };
  const navigate = (url: string) => {
    if (!canNavigate()) return;
    if (allow()) void run({ type: "navigate", address: url });
    else address.set(url);
  };
  watch(active, (attached) => {
    const url = address();
    if (!attached || !url) return;
    address.set(undefined);
    if (allow()) void run({ type: "navigate", address: url });
    else report({ ok: false, code: "browserControlled" });
  });
  return { get pane() { return pane(); }, page, allow, ready, fitting, online, active, issue, pointer, target, frame, shown, loaded, failed, run, scroll, canNavigate, navigate, address };
}

export type BrowserFeed = ReturnType<typeof browserFeed>;

export function followSize(feed: BrowserFeed, box: Accessor<Size>) {
  const resize = pending();
  const size = computed(() => ({
    width: Math.min(3840, Math.round(box().width)),
    height: Math.min(2160, Math.round(box().height)),
  }));
  const aligned = computed(() => {
    const page = feed.page();
    const { width, height } = size();
    return !!page && page.width === Math.round(width * 100 / page.zoom)
      && page.height === Math.round(height * 100 / page.zoom) && page.pixelRatio === browserPixelRatio();
  });
  const desired = computed(() => {
    const page = feed.page();
    const { width, height } = size();
    return page && feed.allow() && !noteDraft(feed.pane.id).picking && page.viewport === "fill" && width >= 160 && height >= 120
      ? [width, height, page.zoom, browserPixelRatio(), page.loading].join("/") : "";
  });
  watch(aligned, (matches) => {
    if (matches) feed.fitting.set(false);
  });
  watch(desired, (key) => {
    resize.cancel();
    const page = feed.page();
    if (!page || !key || aligned()) {
      feed.fitting.set(false);
      return;
    }
    const { width, height } = size();
    feed.fitting.set(true);
    if (page.loading) return;
    const apply = async () => {
      const reply = await feed.run({ type: "resize", width, height, viewport: "fill", zoom: page.zoom }, true);
      if ((!reply || reply.error) && key === desired()) feed.fitting.set(false);
    };
    if (feed.shown()) resize.after(68, () => void apply());
    else resize.frame(() => void apply());
  });
}
