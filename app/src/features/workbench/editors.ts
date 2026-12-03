import { signal, Storage } from "nsh";
import { t } from "nsh/i18n";
import type { ThreadView } from "../../store/client";
import { editorList, editorOpen, type EditorInfoView } from "../../store/workbench";
import { report } from "../shell/feedback";

const preferredKey = "preferred-editor";
const list = signal<EditorInfoView[] | null>(null);
const preferred = signal<string | null>(null);
let loading = false;

export function loadEditors() {
  if (loading || list() !== null) return;
  loading = true;
  Promise.all([editorList(), Storage.getItem(preferredKey).catch(() => null)])
    .then(([editors, saved]) => {
      list.set(editors);
      preferred.set(saved);
    })
    .catch(() => list.set([]))
    .finally(() => {
      loading = false;
    });
}

export const editorLabel = (kind: string) => t(`editor.${kind}`);

export function editorChoices(): EditorInfoView[] {
  return (list() ?? []).filter((editor) => editor.kind !== "terminal");
}

export function preferredEditor(): EditorInfoView | undefined {
  const choices = editorChoices();
  return choices.find((editor) => editor.kind === preferred()) ?? choices.find((editor) => editor.kind !== "finder") ?? choices[0];
}

export function openInEditor(thread: ThreadView, kind?: string, path?: string, remember = false) {
  loadEditors();
  const chosen = kind ?? preferredEditor()?.kind ?? "finder";
  if (remember) {
    preferred.set(chosen);
    Storage.setItem(preferredKey, chosen).catch(() => {});
  }
  editorOpen(thread.threadId, chosen, path, undefined, thread.envId).then(report).catch(() => {});
}
