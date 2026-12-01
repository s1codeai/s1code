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
  setSuggestionOpen,
  suggestion,
  type RichEditorSession,
  type RichNodeViewProps,
  type RichRange,
} from "../../ui/RichEditor";
import type { Suggestion } from "./mentions";
import { MentionChip } from "./MentionPanel";
import { docToDraft, draftToDoc, mentionId, mentionLabel } from "./richDraft";

export type MentionQuery = { query: string; range: RichRange; open: boolean };
export type CapturedKey = { key: string; count: number };

export type ComposerEditor = {
  session: RichEditorSession;
  mention: Signal<MentionQuery | null>;
  captured: Signal<CapturedKey>;
  text: () => string;
  load: (draft: string) => void;
  choose: (entry: Suggestion) => void;
  closeList: () => void;
  setSendKey: (key: "enter" | "mod-enter") => void;
};

export type EditorOptions = {
  modelLabel: (instanceId: string, model: string) => string;
  onChange: (text: string) => void;
  onSend: () => void;
};

const MENTION_KEY = "mention";

function mentionNode() {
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
      <MentionChip id={String(props.node.attrs.id ?? "")} label={String(props.node.attrs.label ?? "")} />
    ),
  });
}

export function createComposerEditor(options: EditorOptions): ComposerEditor {
  const enter = new RichEditorPlugin("send-enter").captureKeys(["Enter"], () => options.onSend());
  const modEnter = new RichEditorPlugin("send-mod-enter").captureKeys(["Mod-Enter"], () => options.onSend());
  const keys = defineExtension({
    name: "composerKeys",
    priority: 1000,
    addProseMirrorPlugins: () => [
      suggestion({ key: MENTION_KEY, char: "@", captureKeys: ["ArrowUp", "ArrowDown", "Enter", "Tab"] }),
      enter,
      modEnter,
    ],
  });
  const session = createRichEditor({
    extensions: [Document, Paragraph, richExtension("text"), HardBreak, History, mentionNode(), keys],
  });
  const mention = signal<MentionQuery | null>(null);
  const captured = signal<CapturedKey>({ key: "", count: 0 });
  let loaded = "";
  const text = () => docToDraft(session.getJSON());
  session.on("revision", () => {
    const state = session.suggestion(MENTION_KEY);
    if (state?.active) {
      mention.set({ query: state.query ?? "", range: state.range, open: state.open });
      if (state.keyCount !== captured().count) captured.set({ key: state.lastKey ?? "", count: state.keyCount });
    } else if (mention() !== null) {
      mention.set(null);
    }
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
      session.setContent(draftToDoc(draft, options.modelLabel));
    },
    choose: (entry) => {
      const active = mention();
      if (!active) return;
      session.run(insertMention(active.range, mentionId(entry.token), mentionLabel(entry.token, entry.label)));
    },
    closeList: () => {
      if (mention()?.open) session.run(setSuggestionOpen(false, MENTION_KEY));
    },
    setSendKey: (key) => {
      enter.capturing = key === "enter";
      modEnter.capturing = key === "mod-enter";
    },
  };
}
