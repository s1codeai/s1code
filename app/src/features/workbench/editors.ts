import { signal, Storage } from "nsh";
import { t } from "nsh/i18n";
import type { ThreadView } from "../../store/client";
import { editorList, editorOpen, type EditorKind, type EditorView } from "../../store/workbench";
import { report } from "../shell/feedback";

const preferredKey = "preferred-editor";
const list = signal<EditorView[] | null>(null);
const preferred = signal<EditorKind | null>(null);
let loading = false;

export function loadEditors() {
  if (loading || list() !== null) return;
  loading = true;
  Promise.all([editorList(), Storage.getItem(preferredKey).catch(() => null)])
    .then(([editors, saved]) => {
      list.set(editors.editors);
      preferred.set(saved as EditorKind | null);
    })
    .catch(() => list.set([]))
    .finally(() => {
      loading = false;
    });
}

export function editorLabel(kind: EditorKind): string {
  switch (kind) {
    case "cursor":
      return t("editor.cursor");
    case "vscode":
      return t("editor.vscode");
    case "zed":
      return t("editor.zed");
    case "windsurf":
      return t("editor.windsurf");
    case "xcode":
      return t("editor.xcode");
    case "sublime":
      return t("editor.sublime");
    case "intellij":
      return t("editor.intellij");
    case "finder":
      return t("editor.finder");
    default:
      return t("editor.terminal");
  }
}

export function editorChoices(): EditorView[] {
  return (list() ?? []).filter((editor) => editor.kind !== "terminal");
}

export function preferredEditor(): EditorView | undefined {
  const choices = editorChoices();
  return choices.find((editor) => editor.kind === preferred()) ?? choices.find((editor) => editor.kind !== "finder") ?? choices[0];
}

export function openInEditor(thread: ThreadView, kind?: EditorKind, path?: string, remember = false) {
  loadEditors();
  const chosen: EditorKind = kind ?? preferredEditor()?.kind ?? "finder";
  if (remember) {
    preferred.set(chosen);
    Storage.setItem(preferredKey, chosen).catch(() => {});
  }
  editorOpen(thread.threadId, chosen, path, undefined, thread.envId).then(report).catch(() => {});
}
