import { signal, type Signal } from "nsh";
import {
  createRichEditor,
  defineExtension,
  Document,
  HardBreak,
  History,
  insertMention,
  Paragraph,
  RichEditorPlugin,
  richExtension,
  replaceSuggestion,
  setSuggestionOpen,
  suggestion,
  type RichEditorSession,
  type RichNodeViewProps,
  type RichRange,
} from "../../ui/RichEditor";
import type { Suggestion } from "./mentions";
import { MentionChip } from "./MentionPanel";
import { markdownDecorations } from "./markdownMarks";
import { docToDraft, draftToDoc, mentionId, mentionLabel } from "./richDraft";

export type MentionQuery = { key: "mention" | "slash"; query: string; range: RichRange; open: boolean };
export type CapturedKey = { key: string; count: number };

type ComposerEditor = {
  session: RichEditorSession;
  mention: Signal<MentionQuery | null>;
  captured: Signal<CapturedKey>;
  text: () => string;
  load: (draft: string) => void;
  choose: (entry: Suggestion) => void;
  closeList: () => void;
  setSendKey: (key: "enter" | "mod-enter", alternate: boolean) => void;
};

export type EditorOptions = {
  envId: () => string;
  modelLabel: (instanceId: string, model: string) => string;
  contextOffsets: (text: string) => ReadonlySet<number>;
  onChange: (text: string) => void;
  onSend: (alternate: boolean) => void;
};

const triggers = ["mention", "slash"] as const;

function mentionNode(envId: () => string) {
  return defineExtension({
    name: "mention",
    node: {
      group: "inline",
      inline: true,
      atom: true,
      selectable: false,
      attrs: { id: { default: null }, label: { default: null }, mentionSuggestionChar: { default: "@" } },
    },
    addNodeView: () => (props: RichNodeViewProps) => (
      <MentionChip id={String(props.node.attrs.id ?? "")} label={String(props.node.attrs.label ?? "")} envId={envId()} />
    ),
  });
}

export function createComposerEditor(options: EditorOptions): ComposerEditor {
  const enter = new RichEditorPlugin("send-enter").captureKeys(["Enter"], () => options.onSend(false));
  const modEnter = new RichEditorPlugin("send-mod-enter").captureKeys(["Mod-Enter"], () => options.onSend(enter.capturing));
  const modShiftEnter = new RichEditorPlugin("send-mod-shift-enter").captureKeys(["Mod-Shift-Enter"], () => options.onSend(true));
  const markdown = new RichEditorPlugin("markdown-preview");
  const keys = defineExtension({
    name: "composerKeys",
    priority: 1000,
    addProseMirrorPlugins: () => [
      ...triggers.map((key) => suggestion({ key, char: key === "mention" ? "@" : "/", captureKeys: ["ArrowUp", "ArrowDown", "Enter", "Tab"] })),
      enter,
      modEnter,
      modShiftEnter,
      markdown,
    ],
  });
  const session = createRichEditor({
    extensions: [Document, Paragraph, richExtension("text"), HardBreak, History, mentionNode(options.envId), keys],
  });
  const mention = signal<MentionQuery | null>(null);
  const captured = signal<CapturedKey>({ key: "", count: 0 });
  let loaded = "";
  let decorated = "";
  const text = () => docToDraft(session.getJSON());
  const decorate = () => {
    const doc = session.getJSON();
    const shape = JSON.stringify(doc);
    if (shape === decorated) return;
    decorated = shape;
    session.setDecorations(markdown.key, markdownDecorations(doc));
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
    decorate();
    const next = text();
    if (next !== loaded) {
      loaded = next;
      options.onChange(next);
    }
  });
  return {
    session,
    mention,
    captured,
    text,
    load: (draft) => {
      if (draft === loaded) return;
      loaded = draft;
      session.setContent(draftToDoc(draft, options.modelLabel, options.contextOffsets(draft)));
    },
    choose: (entry) => {
      const active = mention();
      if (!active) return;
      if (entry.kind === "model" || entry.kind === "thread") {
        session.run(insertMention(active.range, mentionId(entry.token), mentionLabel(entry.token, entry.label)));
      } else {
        session.run(replaceSuggestion(entry.token ? { type: "text", text: entry.token + " " } : [], active.key));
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
