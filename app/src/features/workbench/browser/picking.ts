import { cleanup, computed, lifecycle, signal, type KeyEvent, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { latest, task, watch } from "../../../lib/reactive";
import { pending } from "../../../lib/timers";
import { report } from "../../../shared/feedback";
import { browserInspect, sendBrowserNotes } from "../../../store/browser";
import { agentOf, threadOf } from "../../../store/session";
import type { BrowserHit, BrowserPoint, BrowserRect } from "../../../store/types";
import { changeDraft, noteDraft, type BrowserMark, type BrowserNote } from "./state";
import type { BrowserFeed } from "./surface";

export const tagName = (hit: BrowserHit) => hit.tag === "region" ? t("browser.region") : hit.tag;
export const markName = (hit: BrowserHit) => [tagName(hit), hit.name || hit.selector].filter(Boolean).join(" · ");

export function nextTint(marks: BrowserMark[]) {
  const used = new Set(marks.map((mark) => mark.tint));
  let tint = 0;
  while (used.has(tint)) tint++;
  return tint;
}

function region(start: BrowserPoint, end: BrowserPoint): BrowserRect | null {
  const width = Math.abs(start.x - end.x);
  const height = Math.abs(start.y - end.y);
  if (width < 4 || height < 4) return null;
  return { x: Math.min(start.x, end.x), y: Math.min(start.y, end.y), width, height };
}

function feedback(feed: BrowserFeed) {
  const id = () => feed.pane.id;
  const draft = () => noteDraft(id());
  const supportsImages = () => {
    const thread = threadOf(feed.pane.threadId, feed.pane.envId);
    return thread && agentOf(thread.agentId, feed.pane.envId)?.capabilities.attachments;
  };
  const send = (notes: BrowserNote[]) => {
    const target = feed.target();
    if (!target || !notes.length || !feed.allow()) return;
    const images = supportsImages();
    const result = sendBrowserNotes(target, notes.map(({ marks, text }) => ({
      text, selections: marks.map(({ hit, offset }) => ({
        label: tagName(hit), offset, context: hit.context, png: images ? hit.png : null,
      })),
    })));
    if (!result.ok) return report(result);
    changeDraft(id(), { picking: false, pending: [], edit: undefined });
  };
  const save = () => {
    const { edit, batch, pending } = draft();
    if (!edit?.text.trim() || !edit.marks.length || !feed.allow()) return;
    const note = { marks: edit.marks, text: edit.text };
    if (edit.index !== undefined) {
      changeDraft(id(), { pending: pending.map((item, i) => i === edit.index ? note : item), edit: undefined });
    } else if (batch) changeDraft(id(), { pending: [...pending, note], edit: undefined });
    else send([...pending, note]);
  };
  const revise = (index: number) => {
    const note = draft().pending[index];
    if (note && !draft().edit && feed.allow()) changeDraft(id(), { picking: true, edit: { ...note, index } });
  };
  const remove = (index: number) => {
    if (!draft().edit) changeDraft(id(), { pending: draft().pending.filter((_, i) => i !== index) });
  };
  return { id, draft, supportsImages, send, save, revise, remove };
}

type Probe = { point: BrowserPoint; ancestor: number };
function picker(feed: BrowserFeed, picking: () => boolean) {
  const hover = signal<BrowserHit | undefined>(undefined);
  const box = signal<BrowserRect | null>(null);
  const frame = pending();
  const fresh = latest();
  let cursor: Probe | undefined;
  let queued: Probe | undefined;
  let origin: BrowserPoint | undefined;
  const probe = task(async () => {
    while (queued) {
      const request = queued;
      queued = undefined;
      const target = feed.target();
      if (!target || !picking() || !feed.ready()) return;
      const valid = fresh();
      const hit = await browserInspect(target, request.point, null, false, request.ancestor);
      if (valid() && picking() && target.document === feed.page()?.document && !origin) {
        hover.set(hit.error ? undefined : hit);
        if (cursor === request && !hit.error) cursor.ancestor = hit.ancestor;
      }
    }
  });
  const leave = () => {
    fresh();
    frame.cancel();
    queued = cursor = undefined;
    hover.set(undefined);
  };
  const aim = (point: BrowserPoint, ancestor: number) => {
    cursor = queued = { point, ancestor };
    if (!frame.waiting()) frame.frame(() => void probe());
  };
  const adjust = (step: number) => {
    if (cursor && !origin) aim(cursor.point, Math.max(0, cursor.ancestor + step));
  };
  const start = (point: BrowserPoint) => {
    origin = point;
    frame.cancel();
    queued = undefined;
  };
  const adjusted = (point: BrowserPoint) => cursor && Math.hypot(cursor.point.x - point.x, cursor.point.y - point.y) < 4
    ? cursor.ancestor : 0;
  const move = (point: BrowserPoint) => {
    if (origin) box.set(region(origin, point));
    else if (!adjusted(point)) aim(point, 0);
  };
  const clear = () => {
    origin = undefined;
    box.set(null);
    leave();
  };
  const settled = () => {
    if (!origin) box.set(null);
    if (!cursor) hover.set(undefined);
  };
  const finish = (point: BrowserPoint) => {
    if (!origin) return;
    const area = region(origin, point);
    const ancestor = adjusted(point);
    origin = undefined;
    frame.cancel();
    fresh();
    queued = cursor = undefined;
    return { area, ancestor };
  };
  cleanup(clear);
  return { hover, box, start, move, leave, adjust, finish, clear, settled };
}

export function annotations(feed: BrowserFeed) {
  const actions = feedback(feed);
  const { id, draft } = actions;
  const bypass = signal(false);
  const highlighted = signal<number | undefined>(undefined);
  const active = () => draft().picking && feed.allow();
  const picking = () => active() && !bypass();
  const picks = picker(feed, picking);
  const selection = latest();
  const focus = pending();
  let screen: ViewRef | undefined;
  let insert: ((mark: BrowserMark) => void) | undefined;
  const bind = (add: (mark: BrowserMark) => void) => {
    insert = add;
    cleanup(() => { if (insert === add) insert = undefined; });
  };
  const requests: (Probe & { area: BrowserRect | null; document: number })[] = [];
  const select = task(async () => {
    while (requests.length) {
      const request = requests.shift();
      const target = feed.target();
      if (!request || !target || !picking() || !feed.ready() || request.document !== target.document) continue;
      const { point, area, ancestor } = request;
      const valid = selection();
      const hit = await browserInspect(target, area ? null : point, area, true, area ? 0 : ancestor);
      if (!valid() || !picking() || !feed.active()) continue;
      if (!requests.length) picks.settled();
      if (hit.error || !hit.rect || feed.page()?.document !== target.document) {
        report({ ok: false, code: hit.error ?? "browserStale" });
        continue;
      }
      const mark = {
        hit, id: "1", document: target.document, offset: 0, tint: 0,
        point: area ? { x: area.x + area.width / 2, y: area.y + area.height / 2 } : point,
      };
      if (draft().edit) insert?.(mark);
      else changeDraft(id(), { edit: { marks: [mark], text: "" } });
    }
  });
  const end = (point: BrowserPoint) => {
    const pick = picks.finish(point);
    const page = feed.page();
    if (!pick || !page) return;
    requests.push({ ...pick, point, document: page.document });
    void select();
  };
  const clear = () => {
    picks.clear();
    requests.length = 0;
    selection();
    highlighted.set(undefined);
    bypass.set(false);
  };
  const toggle = () => {
    clear();
    changeDraft(id(), { picking: !draft().picking, edit: undefined });
  };
  const mode = computed(() => {
    if (!active()) return "off";
    return draft().edit ? "edit" : "pick";
  });
  watch(mode, (next) => {
    if (next !== "edit") clear();
    focus.cancel();
    if (next === "pick") focus.frame(() => screen?.focus());
  });
  watch(lifecycle, (status) => { if (status !== "active") bypass.set(false); });
  cleanup(clear);
  const key = (event: KeyEvent, down: boolean) => {
    if (!active() || draft().edit) return;
    if (event.key === " " || event.code === "Space") {
      if (down && !event.repeat) picks.clear();
      bypass.set(down);
    } else if (down && !bypass()) {
      if (event.key === "ArrowUp") picks.adjust(1);
      if (event.key === "ArrowDown") picks.adjust(-1);
    }
  };
  return { ...actions, get id() { return id(); }, ...picks, active, picking, bypass, highlighted, clear, toggle, bind, key, end, busy: select.busy,
    screen: (ref: ViewRef) => { screen = ref; } };
}

export type Notes = ReturnType<typeof annotations>;
