import { keymap, signal, View, type Accessor } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../../lib/reactive";
import { pending } from "../../../lib/timers";
import { browserInspect, sendBrowserNotes } from "../../../store/browser";
import { agentOf, threadOf } from "../../../store/session";
import type { BrowserHit, BrowserPageView, BrowserPoint, BrowserRect } from "../../../store/types";
import { report } from "../../../shared/feedback";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { IconButton } from "../../../ui/IconButton";
import { Input } from "../../../ui/Input";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../../ui/Menu";
import { Switch } from "../../../ui/Switch";
import { Txt } from "../../../ui/Txt";
import { panel } from "../../../ui/styles";
import { changeDraft, noteDraft, type BrowserNote } from "./state";
import { displayRect, type BrowserFeed, type Size } from "./surface";

export function labelFor(hit: BrowserHit) {
  return hit.tag === "region" ? t("browser.region") : [hit.tag, hit.name.slice(0, 38)].filter(Boolean).join(" · ");
}

function region(start: BrowserPoint, end: BrowserPoint): BrowserRect | null {
  const width = Math.abs(start.x - end.x);
  const height = Math.abs(start.y - end.y);
  if (width < 4 || height < 4) return null;
  return { x: Math.min(start.x, end.x), y: Math.min(start.y, end.y), width, height };
}

export function annotations(feed: BrowserFeed) {
  const id = feed.pane.id;
  const draft = () => noteDraft(id);
  const hover = signal<BrowserHit | undefined>(undefined);
  const box = signal<BrowserRect | null>(null);
  const timer = pending();
  let origin: BrowserPoint | undefined;
  const supportsImages = () => {
    const thread = threadOf(feed.pane.threadId, feed.pane.envId);
    return thread && agentOf(thread.agentId, feed.pane.envId)?.capabilities.attachments;
  };
  const send = (notes: BrowserNote[]) => {
    const target = feed.target();
    if (!target || !notes.length) return;
    const result = sendBrowserNotes(target, notes.map(({ hit, text }, i) => ({
      label: `${i + 1} · ${labelFor(hit)}`, text, context: hit.context, png: supportsImages() ? hit.png : null,
    })));
    if (!result.ok) return report(result);
    changeDraft(id, { picking: false, pending: [], edit: undefined });
    hover.set(undefined);
  };
  const save = () => {
    const { edit, batch, pending } = draft();
    if (!edit?.text.trim()) return;
    const notes = [...pending, edit];
    if (batch) changeDraft(id, { pending: notes, edit: undefined });
    else send(notes);
  };
  const select = task(async (point: BrowserPoint, area: BrowserRect | null) => {
    const target = feed.target();
    if (!target || !feed.ready()) return;
    const hit = await browserInspect(target, area ? null : point, area, true);
    if (!draft().picking || !feed.active()) return;
    if (hit.error) return report({ ok: false, code: hit.error });
    if (feed.page()?.document !== target.document) return report({ ok: false, code: "browserStale" });
    hover.set(undefined);
    changeDraft(id, { edit: { hit, text: "", document: target.document } });
  });
  const probe = task(async (point: BrowserPoint) => {
    const target = feed.target();
    if (!target || !feed.ready()) return;
    const hit = await browserInspect(target, point, null, false);
    if (!hit.error && draft().picking && !draft().edit && !origin && target.document === feed.page()?.document) hover.set(hit);
  });
  const start = (point: BrowserPoint) => {
    origin = point;
    timer.cancel();
    hover.set(undefined);
  };
  const move = (point: BrowserPoint) => {
    if (draft().edit || select.busy()) return;
    if (origin) box.set(region(origin, point));
    else timer.after(38, () => void probe(point));
  };
  const clear = () => {
    origin = undefined;
    hover.set(undefined);
    timer.cancel();
    box.set(null);
  };
  const end = (point: BrowserPoint) => {
    if (!origin) return;
    const area = region(origin, point);
    clear();
    void select(point, area);
  };
  const toggle = () => {
    clear();
    changeDraft(id, { picking: !draft().picking });
  };
  return { id, draft, start, move, end, clear, toggle, hover, box, save, send, supportsImages, busy: select.busy };
}

export type Notes = ReturnType<typeof annotations>;

export function AnnotateButton(props: { notes: Notes; compact: boolean; disabled: boolean }) {
  const draft = props.notes.draft;
  const count = () => draft().pending.length;
  return (
    <If when={count()} else={
      <If when={props.compact} else={
        <Button size="small" label={t("browser.annotate")} icon="rename" testID="browser-annotate" disabled={props.disabled}
          selected={draft().picking} onPress={props.notes.toggle} />
      }>
        <IconButton icon="rename" label={t("browser.annotate")} testID="browser-annotate" disabled={props.disabled}
          selected={draft().picking} onPress={props.notes.toggle} />
      </If>
    }>
      <View class="shrink-0 flex-row items-center gap-0.5">
        <Button label={t("browser.sendAll", { count: count() })} size="small" variant="solid" disabled={props.disabled || !!draft().edit}
          testID="browser-send-all" onPress={() => props.notes.send(draft().pending)} />
        <Menu label={t("browser.viewNotes")} align="end" trigger={<MenuIconTrigger icon="chevron-down" size={24} iconSize={14} testID="browser-pending" />}>
          <Each of={draft().pending} key="index">
            {(note, i) => <MenuItem label={t("browser.deleteNote", { number: String(i() + 1) })} description={note().text.slice(0, 80)} icon="trash"
              onSelect={() => changeDraft(props.notes.id, { pending: draft().pending.filter((_, index) => index !== i()) })} />}
          </Each>
          <MenuSeparator />
          <If when={!draft().picking}>
            <MenuItem icon="rename" label={t("browser.moreNotes")} disabled={props.disabled} onSelect={props.notes.toggle} />
          </If>
          <MenuItem label={t("browser.clear")} destructive onSelect={() => changeDraft(props.notes.id, { pending: [] })} />
        </Menu>
      </View>
    </If>
  );
}

type MarkProps = { page: BrowserPageView; size: Size; notes: Notes };
export function SelectionMarks(props: MarkProps) {
  const selected = () => props.notes.draft().edit?.hit ?? props.notes.hover();
  const rect = () => props.notes.box() ?? selected()?.rect;
  const position = (r: BrowserRect) => displayRect(r, props.size, props.page);
  return (
    <View class="absolute inset-0" style={{ pointerEvents: "none" }}>
      <Each of={props.notes.draft().pending} key="index">
        {(note, index) => (
          <If when={note().document === props.page.document ? note().hit.rect : null}>
            {(r) => (
              <View class="absolute border border-focus" style={position(r())}>
                <View class="absolute left-0 top-0 size-5 items-center justify-center rounded-full bg-focus">
                  <Txt tone="on-ink" weight="semibold" size="small">{index() + 1}</Txt>
                </View>
              </View>
            )}
          </If>
        )}
      </Each>
      <If when={props.notes.draft().picking ? rect() : null}>
        {(r) => (
          <View testID="browser-selection" class="absolute border-2 border-focus bg-focus/10" style={position(r())}>
            <View class="absolute -left-0.5 rounded-(--radius-glyph) bg-focus px-1.5 py-0.5" style={{ top: position(r()).top > 23 ? -23 : 0 }}>
              <Txt size="kbd" tone="on-ink" tabular>{t("browser.measure", { tag: selected()?.tag || t("browser.region"), width: String(Math.round(r().width)), height: String(Math.round(r().height)) })}</Txt>
            </View>
          </View>
        )}
      </If>
    </View>
  );
}

function Editor(props: { notes: Notes; note: Accessor<BrowserNote>; left: number; top: number; width: number; disabled: boolean; onHeight: (value: number) => void }) {
  const dismiss = () => changeDraft(props.notes.id, { edit: undefined });
  keymap.bind("escape", dismiss, { when: "always", overFocused: true });
  const save = () => { if (!props.disabled) props.notes.save(); };
  const batch = () => props.notes.draft().batch;
  return (
    <View testID="browser-note" class={`absolute z-20 gap-2 p-3 shadow-md ${panel}`} onLayout={({ bounds }) => props.onHeight(bounds.size.height)}
      style={{ left: props.left, top: props.top, width: props.width }}>
      <View class="flex-row items-center gap-2">
        <Icon name="rename" size={14} tone="focus" />
        <Txt size="small" weight="medium" grow lines={1}>{labelFor(props.note().hit)}</Txt>
        <IconButton size={20} iconSize={14} icon="close" label={t("common.cancel")} testID="browser-note-dismiss" onPress={dismiss} />
      </View>
      <Input variant="box" autoFocus testID="browser-note-input" value={props.note().text} placeholder={t("browser.feedback")}
        onChange={(text) => changeDraft(props.notes.id, { edit: { ...props.note(), text } })}
        onSubmit={save} onShortcutSubmit={save} />
      <If when={!props.notes.supportsImages()}><Txt size="small" tone="3">{t("browser.noImages")}</Txt></If>
      <View class="flex-row flex-wrap items-center gap-2 border-t border-line-1 pt-2">
        <Switch label={t("browser.batch")} checked={batch()} testID="browser-note-batch" onChange={(next) => changeDraft(props.notes.id, { batch: next })} />
        <Txt size="small" tone="2" grow>{t("browser.batch")}</Txt>
        <Button label={batch() ? t("browser.save") : t("browser.send")} variant="solid" testID="browser-note-submit"
          disabled={props.disabled || !props.note().text.trim()} onPress={save} />
      </View>
    </View>
  );
}

export function NoteEditor(props: { feed: BrowserFeed; notes: Notes; area: Size; frame: BrowserRect }) {
  const height = signal(164);
  const width = () => Math.min(316, props.area.width - 16);
  const anchor = () => {
    const page = props.feed.page();
    const rect = props.notes.draft().edit?.hit.rect;
    if (!page || !rect) return { left: 8, top: 8 };
    const r = displayRect(rect, props.frame, page);
    const below = props.frame.y + r.top + r.height + 12;
    const above = props.frame.y + r.top - 30 - height();
    const top = below + height() < props.area.height || above < 8 ? below : above;
    return {
      left: Math.max(8, Math.min(props.frame.x + r.left, props.area.width - width() - 8)),
      top: Math.max(8, Math.min(top, props.area.height - height() - 8)),
    };
  };
  return (
    <If when={props.notes.draft().edit}>
      {(note) => (
        <Editor note={note} notes={props.notes} left={anchor().left} top={anchor().top} width={width()}
          disabled={!props.feed.allow()} onHeight={(value) => height.set(value)} />
      )}
    </If>
  );
}
