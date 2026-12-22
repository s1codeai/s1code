import { cleanup, signal } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../../lib/reactive";
import { report } from "../../../shared/feedback";
import { browserInspect, nativeSnapshots, sendBrowserNotes } from "../../../store/browser";
import { environmentName } from "../../../shared/names";
import { agentOf, environmentOf, threadOf } from "../../../store/session";
import type { BrowserHit, BrowserPoint } from "../../../store/types";
import { loopbackLink } from "./forward";
import { changeDraft, noteDraft, type BrowserMark, type BrowserNote } from "./state";
import { crop, type BrowserFeed, type Size } from "./surface";

export const tagName = (hit: BrowserHit) => hit.tag === "region" ? t("browser.region") : hit.tag;
export const markName = (hit: BrowserHit) => [tagName(hit), hit.name || hit.selector].filter(Boolean).join(" · ");

export function nextTint(marks: BrowserMark[]) {
  const used = new Set(marks.map((mark) => mark.tint));
  let tint = 0;
  while (used.has(tint)) tint++;
  return tint;
}

function feedback(feed: BrowserFeed) {
  const id = () => feed.pane.id;
  const draft = () => noteDraft(id());
  const supportsImages = () => {
    const thread = threadOf(feed.pane.threadId, feed.pane.envId);
    return !!(nativeSnapshots && thread && agentOf(thread.agentId, feed.pane.envId)?.capabilities.attachments);
  };
  const send = (notes: BrowserNote[]) => {
    const target = feed.chat();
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

export function annotations(feed: BrowserFeed) {
  const actions = feedback(feed);
  const { id, draft } = actions;
  const bypass = signal(false);
  const highlighted = signal<number>();
  const active = () => draft().picking;
  let insert: ((mark: BrowserMark) => void) | undefined;
  const bind = (add: (mark: BrowserMark) => void) => {
    insert = add;
    cleanup(() => { if (insert === add) insert = undefined; });
  };
  const toggle = () => {
    bypass.set(false);
    changeDraft(id(), { picking: !active(), edit: undefined });
  };
  const pending: { mark: BrowserMark; size: Size }[] = [];
  const capture = task(async () => {
    while (pending.length) {
      const request = pending.shift();
      if (!request) return;
      const { mark, size } = request;
      const valid = () => feed.page().document === mark.document && draft().edit?.marks.some((other) => other.hit === mark.hit);
      if (!mark.hit.rect || !valid()) continue;
      const png = await feed.capture(crop(mark.hit.rect, size));
      if (!valid()) continue;
      if (png) mark.hit.png = png;
      else report({ ok: false }, () => t("browser.snapshotFailed"));
    }
  });
  cleanup(() => { pending.length = 0; });
  const select = (point: BrowserPoint, width: number, height: number, data: string) => {
    if (!active() || bypass() || !feed.ready() || pending.length >= 16) return;
    const { url, file } = feed.page();
    const machine = feed.machine() === feed.pane.envId || !loopbackLink(url) ? undefined
      : environmentName(environmentOf(feed.machine()), feed.machine());
    const hit = browserInspect({ url, file, machine }, width, height, data);
    if (!hit?.rect) return;
    feed.patch({ width, height });
    if (hit.scroll) feed.scroll.set(hit.scroll);
    const mark = {
      hit, id: "1", document: feed.page().document, offset: 0, tint: 0,
      point: hit.tag === "region" ? { x: hit.rect.x + hit.rect.width / 2, y: hit.rect.y + hit.rect.height / 2 } : point,
    };
    if (draft().edit) insert?.(mark);
    else changeDraft(id(), { edit: { marks: [mark], text: "" } });
    if (actions.supportsImages()) {
      pending.push({ mark, size: { width, height } });
      void capture();
    }
  };
  return { ...actions, get id() { return id(); }, active, bypass, highlighted, toggle, bind, select, busy: capture.busy };
}

export type Notes = ReturnType<typeof annotations>;
