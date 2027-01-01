import { cleanup, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { ChoiceItem, Menu, MenuTrigger } from "../../ui/Menu";
import { createRichEditor, defineExtension, Document, HardBreak, History, LineBreak, Paragraph, RichEditor, RichEditorPlugin, richExtension } from "../../ui/RichEditor";
import { createMarkdownEditing } from "../composer/markdownEditing";
import type { LineStyle } from "../composer/markdownLines";
import { docToDraft, inlineDocument } from "../composer/richDraft";

const styles: Record<LineStyle, () => string> = {
  heading: () => t("task.style.heading"),
  bullet: () => t("task.style.bullet"),
  check: () => t("task.style.check"),
  quote: () => t("task.style.quote"),
  text: () => t("task.style.text"),
};
const order = ["check", "heading", "bullet", "quote", "text"] as const satisfies readonly LineStyle[];

export function createPageEditor(before: string, onSave: () => void) {
  const text = signal(before);
  const editing = createMarkdownEditing(() => session, true);
  const wrap = (key: string, mark: string) => {
    const plugin = new RichEditorPlugin(`page-${key}`).captureKeys([key], () => editing.wrap(mark));
    plugin.capturing = true;
    return plugin;
  };
  const save = new RichEditorPlugin("page-save").captureKeys(["Mod-Enter"], onSave);
  save.capturing = true;
  const keys = defineExtension({
    name: "pageKeys",
    priority: 1000,
    addProseMirrorPlugins: () => [save, wrap("Mod-b", "**"), wrap("Mod-i", "*"), wrap("Mod-e", "`"), editing.tab, editing.newline, editing.outdent, editing.links],
  });
  const session = createRichEditor({
    doc: inlineDocument(before, []),
    extensions: [Document, Paragraph, richExtension("text"), HardBreak, LineBreak, History, keys],
  });
  cleanup(session.on("update", () => {
    const doc = session.getJSON();
    editing.follow(doc);
    text.set(docToDraft(doc));
  }));
  cleanup(session.on("selectionUpdate", () => editing.follow()));
  const end = session.characters("nodeSize") - 3;
  session.dispatch({ steps: [], selection: { type: "text", anchor: end, head: end } });
  editing.follow(session.getJSON());
  return { session, text, style: editing.style };
}

export function PageEditor(props: { editor: ReturnType<typeof createPageEditor>; placeholder: string }) {
  const { session } = untracked(() => props.editor);
  return <View class="w-full"><RichEditor page autoFocus editor={session} placeholder={props.placeholder} testID="task-text" /></View>;
}

export function StyleMenu(props: { editor: ReturnType<typeof createPageEditor> }) {
  return (
    <Menu label={t("task.style")} align="end" placement="top" trigger={<MenuTrigger variant="toolbar" label={t("task.style")} testID="task-style" />}>
      <Each of={[...order]} key={(kind) => kind}>
        {(kind) => <ChoiceItem label={styles[kind()]()} testID={`task-style-${kind()}`} onSelect={() => props.editor.style(kind())} />}
      </Each>
    </Menu>
  );
}
