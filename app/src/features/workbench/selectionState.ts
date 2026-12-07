import { signal, untracked } from "nsh";
import { watch } from "../../lib/reactive";
import { currentThreadId } from "../../store/selection";
import { activeWorkbenchPane } from "../../shared/panes";

import type { SelectionRecord } from "./selection";

type Selection = { thread: string; pane: string; read: () => SelectionRecord | null };
const selected = signal<Selection | null>(null);

export function trackSelection(paneId: () => string, read: Selection["read"]) {
  const shown = () => {
    const thread = currentThreadId();
    const pane = paneId();
    return thread && activeWorkbenchPane()?.id === pane ? { thread, pane } : null;
  };
  watch(shown, (target) => {
    if (!target) return;
    const entry = { ...target, read };
    selected.set(entry);
    return () => {
      if (untracked(selected) === entry) selected.set(null);
    };
  });
}

export function activeSelection(thread: string, pane: string) {
  const entry = selected();
  return entry?.thread === thread && entry.pane === pane ? entry.read() : null;
}
