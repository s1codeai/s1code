import { cleanup, createMotion, keymap, signal, untracked, View, type Accessor } from "nsh";
import { t } from "nsh/i18n";
import { clamp } from "../../../lib/collections";
import type { BrowserRect } from "../../../store/types";
import { AnnotationChip } from "../../../ui/Annotation";
import { Icon } from "../../../ui/Icon";
import { IconButton } from "../../../ui/IconButton";
import { floatingNote } from "../../../ui/styles";
import { Tip } from "../../../ui/Tip";
import { motionEnabled } from "../../../ui/motion";
import {
  createRichEditor, defineExtension, Document, HardBreak, History, insertContentAt, LineBreak, Paragraph, RichEditor, RichEditorPlugin, richExtension,
} from "../../../ui/RichEditor";
import { Switch } from "../../../ui/Switch";
import { Txt } from "../../../ui/Txt";
import { attachmentExtension, removeInline } from "../../composer/editor";
import { selectionRange } from "../../composer/markdownEditing";
import { attachmentNode, editorDraft, inlineDocument } from "../../composer/richDraft";
import { markName, nextTint, tagName, type Notes } from "./picking";
import { changeDraft, type BrowserMark, type BrowserNote } from "./state";
import { displayRect, relativeMark, type BrowserFeed, type Size } from "./surface";

function createNoteEditor(notes: Notes, original: BrowserNote, submit: () => void) {
  const marks = new Map(original.marks.map((mark) => [mark.id, mark]));
  const chipSizes = signal(new Map<string, number>());
  const measure = (id: string, width: number) => {
    if (chipSizes().get(id) !== width) chipSizes.update((sizes) => new Map(sizes).set(id, width));
  };
  const attachment = attachmentExtension((node) => {
    const mark = () => marks.get(String(node.node.attrs.id));
    return <If when={mark()}>{(current) => (
      <AnnotationChip label={tagName(current().hit)} tint={current().tint} selector={current().hit.selector}
        measure={(width) => measure(current().id, width)} name={markName(current().hit)} testID={`browser-chip-${current().id}`} />
    )}</If>;
  });
  const onEnter = new RichEditorPlugin("annotation-submit").captureKeys(["Enter", "Mod-Enter"], () => {
    if (!session.composing) submit();
  });
  const keys = defineExtension({
    name: "annotationKeys",
    priority: 1000,
    addProseMirrorPlugins: () => [onEnter],
  });
  const session = createRichEditor({
    doc: inlineDocument(original.text, original.marks),
    extensions: [Document, Paragraph, richExtension("text"), HardBreak, LineBreak, History, attachment, keys],
  });
  onEnter.capturing = true;
  const sync = () => {
    const previous = notes.draft().edit;
    if (!previous) return;
    const { text, positions } = editorDraft(session.getJSON());
    if (text === previous.text && positions.length === previous.marks.length &&
      positions.every(({ id, offset }, i) => id === previous.marks[i]?.id && offset === previous.marks[i]?.offset)) return;
    const next: BrowserMark[] = [];
    for (const { id, offset } of positions) {
      const mark = marks.get(id);
      if (mark) next.push({ ...mark, offset });
    }
    changeDraft(notes.id, { edit: { ...previous, text, marks: next } });
  };
  cleanup(session.on("revision", sync));
  const end = session.characters("nodeSize") - 3;
  session.dispatch({ steps: [], selection: { type: "text", anchor: end, head: end } });
  const separateHistory = () => session.dispatch({ steps: [], meta: { "closeHistory$": true } });
  notes.bind((next) => {
    const active = notes.draft().edit?.marks ?? [];
    const same = active.find((mark) => mark.document === next.document && mark.hit.context === next.hit.context);
    separateHistory();
    if (same) removeInline(session, same.id);
    else {
      const id = String(Math.max(0, ...Array.from(marks.keys(), Number)) + 1);
      marks.set(id, { ...next, id, tint: nextTint(active) });
      session.run(insertContentAt(selectionRange(session), [attachmentNode(id)], { updateSelection: true }));
    }
    separateHistory();
    sync();
    session.focus();
  });
  return { session, chipSizes };
}

type Edit = BrowserNote & { index?: number };

function Editor(props: { notes: Notes; edit: Accessor<Edit>; left: number; top: number; width: number; onHeight: (value: number) => void }) {
  const { notes } = props;
  const dismiss = () => changeDraft(notes.id, { edit: undefined });
  keymap.bind("escape", dismiss, { when: "always", overFocused: true });
  const editing = () => props.edit().index !== undefined;
  const batch = () => notes.draft().batch;
  const action = () => {
    if (editing()) return "check";
    return batch() ? "plus" : "arrow-up";
  };
  const ready = () => !notes.busy() && !!props.edit().text.trim() && !!props.edit().marks.length;
  const save = () => { if (ready()) notes.save(); };
  const { session, chipSizes } = createNoteEditor(notes, untracked(props.edit), save);
  const placeholder = () => {
    const { text, marks } = props.edit();
    const first = marks[0];
    return !text && first && marks.length === 1 ? chipSizes().get(first.id) : null;
  };
  const motion = createMotion({ enter: untracked(motionEnabled) ? {
    duration: 145, easing: "easeOut", keyframes: { opacity: [0, 1], scale: [0.975, 1], translateY: [3, 0] },
  } : undefined });
  return (
    <View testID="browser-note" class={`absolute z-20 gap-1 bg-pick-panel shadow-lg ${floatingNote}`}
      onLayout={({ bounds }) => props.onHeight(bounds.size.height)}
      style={{ ...motion.style, left: props.left, top: props.top, width: props.width }}>
      <View class="min-h-6 min-w-0 flex-row items-start gap-1">
        <RichEditor annotation autoFocus testID="browser-note-input" editor={session} placeholder={t("browser.feedback")} />
        <If when={placeholder()}>
          {(width) => (
            <View class="absolute right-6 top-0 h-6 justify-center pointer-events-none" style={{ left: width() + 9 }}>
              <Txt tone="3" size="nav" lines={1} shrink>{t("browser.feedback")}</Txt>
            </View>
          )}
        </If>
        <IconButton size="small" icon="close" label={t("common.cancel")} testID="browser-note-dismiss" onPress={dismiss} />
      </View>
      <View class="min-w-0 flex-row items-center gap-1.5">
        <If when={!editing()} else={<Txt tone="2" size="ui">{t("browser.editing", { number: String((props.edit().index ?? 0) + 1) })}</Txt>}>
          <Txt size="nav" tone="2" lines={1} shrink>{t("browser.batch")}</Txt>
          <Switch compact label={t("browser.batch")} checked={batch()} testID="browser-note-batch" onChange={(next) => changeDraft(notes.id, { batch: next })} />
        </If>
        <View class="min-w-0 flex-1" />
        <If when={!notes.supportsImages()}>
          <View accessibilityLabel={t("browser.noImages")} tooltip={<Tip label={t("browser.noImages")} />}>
            <Icon name="info" size={14} tone="3" />
          </View>
        </If>
        <IconButton icon={action()} variant="solid"
          label={batch() || editing() ? t("browser.save") : t("browser.send")} testID="browser-note-submit"
          disabled={!ready()} busy={notes.busy()} onPress={save} />
      </View>
    </View>
  );
}

export function NoteEditor(props: { feed: BrowserFeed; notes: Notes; area: Size; frame: BrowserRect }) {
  const height = signal(72);
  const width = () => Math.min(320, Math.max(0, props.area.width - 16));
  const anchor = (first?: BrowserMark) => {
    const page = props.feed.page();
    const rect = first && page && relativeMark(first, page, props.feed.scroll());
    const r = page && rect ? displayRect(rect, props.frame, page) : undefined;
    if (!r) return { left: Math.max(8, props.area.width - width() - 12), top: 12 };
    const below = props.frame.y + r.top + r.height + 16;
    const above = props.frame.y + r.top - 36 - height();
    const top = below + height() + 8 <= props.area.height || above < 8 ? below : above;
    return {
      left: clamp(props.frame.x + r.left + r.width - width(), 8, props.area.width - width() - 8),
      top: clamp(top, 8, props.area.height - height() - 8),
    };
  };
  return (
    <If when={props.notes.active() ? props.notes.draft().edit : null}>
      {(edit) => {
        const first = untracked(edit).marks[0];
        const at = () => anchor(first);
        return <Editor edit={edit} notes={props.notes} left={at().left} top={at().top} width={width()} onHeight={height.set} />;
      }}
    </If>
  );
}
