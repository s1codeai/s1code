import { signal, type JSX, type Signal } from "nsh";
import {
  command,
  createRichEditor,
  defineExtension,
  deleteRange,
  insertContent,
  insertContentAt,
  insertText,
  Document,
  HardBreak,
  History,
  insertMention,
  LineBreak,
  Paragraph,
  RichEditorPlugin,
  richExtension,
  replaceSuggestion,
  scrollIntoView,
  setSuggestionOpen,
  suggestion,
  type RichEditorSession,
  type RichNodeJSON,
  type RichNodeViewProps,
  type RichRange,
  type RichStepJSON,
} from "../../ui/RichEditor";
import type { AttachmentEdit } from "../../shared/drafts";
import type { AttachmentPosition } from "../../store/types";
import { InlineAttachment, type draftMedia } from "./Attachments";
import type { Suggestion } from "./mentions";
import { MentionChip } from "./MentionPanel";
import { breakLine, continues, nest, nests, type LineChange } from "./markdownLines";
import { createMarkdownDecorations, documentLines, type DocumentLines } from "./markdownMarks";
import { attachmentNode, docToDraft, draftToDoc, editorDraft, invocationId, mentionId, mentionLabel, type Invocations } from "./richDraft";

export type MentionQuery = { key: "mention" | "slash"; query: string; range: RichRange; open: boolean };
export type CapturedKey = { key: string; count: number };

type ComposerEditor = {
  session: RichEditorSession;
  mention: Signal<MentionQuery | null>;
  captured: Signal<CapturedKey>;
  text: () => string;
  startMention: (prompt?: string) => void;
  startMenu: () => void;
  narrow: () => void;
  clearQuery: () => void;
  load: (draft: string, tokens: Invocations) => void;
  insertAttachments: (ids: string[]) => void;
  removeAttachment: (id: string) => void;
  choose: (entry: Suggestion) => void;
  closeList: () => void;
  setSendKey: (key: "enter" | "mod-enter", alternate: boolean) => void;
};

export type EditorOptions = {
  envId: () => string;
  draftKey: () => string | null;
  modelLabel: (instanceId: string, model: string) => string;
  contextOffsets: (text: string) => ReadonlySet<number>;
  media: ReturnType<typeof draftMedia>;
  renderReference?: (token: string) => JSX.Element | undefined;
  onChange: (text: string, edit?: AttachmentEdit) => void;
  onSend: (alternate: boolean) => void;
};

const triggers = ["mention", "slash"] as const;

const atom = { group: "inline", inline: true, atom: true, selectable: false };
export function attachmentExtension(render: (props: RichNodeViewProps) => JSX.Element) {
  return defineExtension({
    name: "attachment", node: { ...atom, attrs: { id: { default: null } } }, addNodeView: () => render,
  });
}

function inlineNodes(options: EditorOptions) {
  const id = { default: null };
  const addNodeView = () => (props: RichNodeViewProps) => (
    <If when={props.node.type === "mention"} else={
      <If when={options.media().find((item) => item.id === props.node.attrs.id)}>
        {(item) => <InlineAttachment item={item()} />}
      </If>
    }>
      {() => options.renderReference?.(String(props.node.attrs.id)) ??
        <MentionChip id={String(props.node.attrs.id ?? "")} label={String(props.node.attrs.label ?? "")} envId={options.envId()} draftKey={options.draftKey()} />}
    </If>
  );
  return [
    defineExtension({
      name: "mention",
      node: { ...atom, attrs: { id, label: { default: null }, mentionSuggestionChar: { default: "@" } }, renderText: "{label}" },
      addNodeView,
    }),
    attachmentExtension(addNodeView()),
  ];
}

export function selectionRange(session: RichEditorSession): RichRange {
  const { anchor = 1, head = anchor } = session.selection;
  return { from: Math.min(anchor, head), to: Math.max(anchor, head) };
}

function documentEnd(doc: RichNodeJSON) {
  const { lines, offsets } = documentLines(doc);
  return (offsets.at(-1) ?? 1) + (lines.at(-1)?.length ?? 0);
}

function lineAt({ offsets }: DocumentLines, pos: number) {
  const line = Math.max(0, offsets.findLastIndex((offset) => offset <= pos));
  return { line, column: pos - (offsets[line] ?? 0) };
}

function changeLines(session: RichEditorSession, { offsets }: DocumentLines, { edits, split }: LineChange) {
  const { anchor = 1, head = anchor } = session.selection;
  const placed = edits.map(({ line, from, to, text }) => ({ from: (offsets[line] ?? 0) + from, to: (offsets[line] ?? 0) + to, text }));
  const steps: RichStepJSON[] = placed.map(({ from, to, text }) => ({
    stepType: "replace", from, to, slice: { content: text ? [{ type: "text", text }] : [] },
  }));
  const moved = (pos: number) => {
    let shift = 0;
    for (const { from, to, text } of placed) {
      if (to <= pos) shift += text.length - (to - from);
      else if (from < pos) return from + shift + text.length;
    }
    return pos + shift;
  };
  let selection = { type: "text", anchor: moved(anchor), head: moved(head) };
  if (split !== undefined) {
    const content = [{ type: "paragraph" }, { type: "paragraph", content: [{ type: "text", text: split }] }];
    steps.unshift({ stepType: "replace", from: head, to: head, slice: { content, openStart: 1, openEnd: 1 } });
    const caret = head + 2 + split.length;
    selection = { type: "text", anchor: caret, head: caret };
  }
  session.dispatch({ steps: steps.reverse(), selection });
  session.run(scrollIntoView());
}

const LINK = /^https?:\/\/\S+$/;

export function removeInline(session: RichEditorSession, id: string) {
  let pos = 1;
  for (const block of session.getJSON().content ?? []) {
    for (const node of block.content ?? []) {
      if (node.type === "attachment" && node.attrs?.id === id) return session.run(deleteRange({ from: pos, to: pos + 1 }));
      pos += node.text?.length ?? 1;
    }
    pos += 2;
  }
  return false;
}

function samePositions(a: AttachmentPosition[], b: AttachmentPosition[]) {
  return a.length === b.length && a.every(({ id, offset }, i) => id === b[i]?.id && offset === b[i]?.offset);
}

export function createComposerEditor(options: EditorOptions): ComposerEditor {
  const enter = new RichEditorPlugin("send-enter").captureKeys(["Enter"], () => options.onSend(false));
  const modEnter = new RichEditorPlugin("send-mod-enter").captureKeys(["Mod-Enter"], () => options.onSend(enter.capturing));
  const modShiftEnter = new RichEditorPlugin("send-mod-shift-enter").captureKeys(["Mod-Shift-Enter"], () => options.onSend(true));
  const markdown = new RichEditorPlugin("markdown-preview").handlePaste((_, { text }) => {
    const { from, to } = selectionRange(session);
    const url = text.trim();
    const label = session.textBetween(from, to);
    if (!LINK.test(url) || label.length !== to - from || !label.trim() || /[\n[\]]/.test(label)) return false;
    return session.run(insertText(`[${label}](${url})`));
  });
  const linesNow = () => {
    const source = documentLines(session.getJSON());
    const { from, to } = selectionRange(session);
    return { source, first: lineAt(source, from), last: lineAt(source, to) };
  };
  const newline = new RichEditorPlugin("continue-line").captureKeys(["Enter", "Shift-Enter"], () => {
    const { source, first, last } = linesNow();
    const change = first.line === last.line && first.column === last.column ? breakLine(source.lines, first.line, first.column) : null;
    if (change) changeLines(session, source, change);
    else session.run(command("splitBlock"));
  });
  const nestLines = (outward: boolean) => {
    const { source, first, last } = linesNow();
    if (!nests(source.lines, first.line, last.line)) return false;
    const change = nest(source.lines, first.line, last.line, outward);
    if (change.edits.length) changeLines(session, source, change);
    return true;
  };
  const tab = new RichEditorPlugin("insert-tab").captureKeys(["Tab"], () => {
    if (!nestLines(false)) session.run(insertText("\t"));
  });
  const outdent = new RichEditorPlugin("outdent-line").captureKeys(["Shift-Tab"], () => nestLines(true));
  tab.capturing = true;
  const keys = defineExtension({
    name: "composerKeys",
    priority: 1000,
    addProseMirrorPlugins: () => [
      ...triggers.map((key) => suggestion({ key, char: key === "mention" ? "@" : "/", captureKeys: ["ArrowUp", "ArrowDown", "Enter", "Tab"] })),
      tab,
      enter,
      modEnter,
      modShiftEnter,
      newline,
      outdent,
      markdown,
    ],
  });
  const session = createRichEditor({
    extensions: [Document, Paragraph, richExtension("text"), HardBreak, LineBreak, History, ...inlineNodes(options), keys],
  });
  const mention = signal<MentionQuery | null>(null, {
    equals: (a, b) => a?.key === b?.key && a?.query === b?.query && a?.open === b?.open
      && a?.range.from === b?.range.from && a?.range.to === b?.range.to,
  });
  const captured = signal<CapturedKey>({ key: "", count: 0 });
  let loaded = editorDraft(session.getJSON());
  let restoredWith: Invocations | undefined;
  const marks = createMarkdownDecorations();
  const text = () => docToDraft(session.getJSON());
  const sync = (doc = session.getJSON()) => {
    const next = editorDraft(doc);
    const moved = !samePositions(next.positions, loaded.positions);
    if (next.text === loaded.text && !moved) return;
    const removed = moved ? loaded.positions.filter(({ id }) => !next.positions.some((pos) => pos.id === id)).map(({ id }) => id) : [];
    restoredWith = undefined;
    loaded = next;
    options.onChange(next.text, moved ? { positions: next.positions, removed } : undefined);
  };
  let written: DocumentLines = documentLines(session.getJSON());
  const follow = (doc?: RichNodeJSON) => {
    if (doc) written = documentLines(doc);
    const range = selectionRange(session);
    const first = lineAt(written, range.from).line;
    const last = lineAt(written, range.to).line;
    newline.capturing = range.from === range.to && continues(written.lines, first);
    outdent.capturing = nest(written.lines, first, last, true).edits.length > 0;
    const next = marks(range, doc && written);
    if (next) session.setDecorations(markdown.key, next);
  };
  const counts = { mention: 0, slash: 0 };
  session.on("revision", () => {
    let active: MentionQuery | null = null;
    for (const key of triggers) {
      const state = session.suggestion(key);
      if (!state) continue;
      if (state.active) {
        active = { key, query: state.query ?? "", range: state.range, open: state.open };
        if (state.lastKey && state.keyCount > counts[key]) {
          captured.set({ key: state.lastKey, count: captured().count + 1 });
        }
      }
      counts[key] = state.keyCount;
    }
    mention.set(active);
  });
  session.on("update", () => {
    const doc = session.getJSON();
    follow(doc);
    sync(doc);
  });
  session.on("selectionUpdate", () => follow());
  const trigger = (text: string) => {
    const { from } = selectionRange(session);
    const before = from > 1 ? session.nodeAt(from - 1)?.type : undefined;
    const separate = before === "mention" || before === "attachment"
      || (before === "text" && /\S$/u.test(session.textBetween(from - 1, from)));
    session.run(insertContent({ type: "text", text: `${separate ? " " : ""}${text}` }));
    session.focus();
  };
  return {
    session,
    mention,
    captured,
    text,
    startMention: (prompt) => trigger(`${prompt ? `${prompt} ` : ""}@`),
    startMenu: () => trigger("/"),
    narrow: () => {
      const active = mention();
      if (active) session.run(replaceSuggestion("@", active.key));
      session.focus();
    },
    clearQuery: () => {
      const active = mention();
      if (active) session.run(replaceSuggestion([], active.key));
    },
    load: (draft, tokens) => {
      const media = options.media();
      const refresh = restoredWith && restoredWith !== tokens && /(?:^|\s)[/$]/.test(draft) && !session.composing;
      if (!refresh && loaded.text === draft && loaded.positions.length === media.length && loaded.positions.every((p, i) => p.id === media[i]?.id)) return;
      const positions = media.map(({ id, offset }) => ({
        id, offset: Math.min(draft.length, offset ?? loaded.positions.find((p) => p.id === id)?.offset ?? draft.length),
      }));
      loaded = { text: draft, positions };
      restoredWith = tokens;
      const doc = draftToDoc(draft, options.modelLabel, options.contextOffsets(draft), positions, tokens);
      const end = documentEnd(doc);
      session.dispatch({
        steps: [{ stepType: "replace", from: 0, to: session.characters("nodeSize") - 2, slice: { content: doc.content } }],
        selection: { type: "text", anchor: end, head: end },
        meta: { addToHistory: false },
      });
    },
    insertAttachments: (ids) => {
      session.run(insertContentAt(selectionRange(session), ids.map(attachmentNode), { updateSelection: true }));
      sync();
      session.focus();
    },
    removeAttachment: (id) => {
      if (removeInline(session, id)) sync();
    },
    choose: (entry) => {
      const active = mention();
      if (!active) return;
      if (entry.kind === "start") {
        session.run(replaceSuggestion(entry.text, active.key));
      } else if (!entry.token) {
        session.run(replaceSuggestion([], active.key));
      } else if (entry.kind === "command" || entry.kind === "skill") {
        session.run(insertMention(active.range, invocationId(entry.kind, entry.token), entry.token));
      } else {
        session.run(insertMention(active.range, mentionId(entry.token), mentionLabel(entry.token, entry.label)));
      }
      session.focus();
    },
    closeList: () => {
      const active = mention();
      if (active?.open) session.run(setSuggestionOpen(false, active.key));
    },
    setSendKey: (key, alternate) => {
      enter.capturing = key === "enter";
      modEnter.capturing = key === "mod-enter" || alternate;
      modShiftEnter.capturing = key === "mod-enter" && alternate;
    },
  };
}
