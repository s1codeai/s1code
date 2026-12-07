import { signal } from "nsh";
import { t } from "nsh/i18n";
import { persisted } from "../../lib/persisted";
import { task } from "../../lib/reactive";
import type { ThreadView, EditorKind, EditorView } from "../../store/types";
import { editorList, editorOpen } from "../../store/workbench";
import { report } from "../../shared/feedback";
import { LOCAL } from "../../store/session";

const editorLabels: Record<EditorKind, () => string> = {
  cursor: () => t("editor.cursor"),
  vscode: () => t("editor.vscode"),
  zed: () => t("editor.zed"),
  windsurf: () => t("editor.windsurf"),
  xcode: () => t("editor.xcode"),
  sublime: () => t("editor.sublime"),
  intellij: () => t("editor.intellij"),
  finder: () => t("editor.finder"),
  terminal: () => t("editor.terminal"),
};

function isEditorKind(raw: string): raw is EditorKind {
  return Object.hasOwn(editorLabels, raw);
}

const list = signal<EditorView[] | null>(null);
const preferred = persisted<EditorKind | null>("preferred-editor", null, {
  parse: (raw) => (isEditorKind(raw) ? raw : undefined),
  format: (kind) => kind ?? "",
});

export const loadEditors = task(async () => {
  if (list() !== null) return;
  await editorList()
    .then((editors) => list.set(editors.editors))
    .catch(() => list.set([]));
});

export function editorLabel(kind: EditorKind): string {
  return editorLabels[kind]();
}

export function editorChoices(): EditorView[] {
  return (list() ?? []).filter((editor) => editor.kind !== "terminal");
}

export function preferredEditor(): EditorView | undefined {
  const choices = editorChoices();
  return choices.find((editor) => editor.kind === preferred()) ?? choices.find((editor) => editor.kind !== "finder") ?? choices[0];
}

export const opensLocally = (thread: Pick<ThreadView, "envId"> | undefined) => thread?.envId === LOCAL;

export function openInEditor(thread: ThreadView, kind?: EditorKind, path?: string, remember = false) {
  void loadEditors();
  const chosen: EditorKind = kind ?? preferredEditor()?.kind ?? "finder";
  if (remember) preferred.set(chosen);
  editorOpen(thread, chosen, path).then(report).catch(() => {});
}
