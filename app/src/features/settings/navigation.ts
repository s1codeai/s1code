import { effect, signal, type ViewRef } from "nsh";
import { setSettingsOpen, setSettingsPage, type SettingsPage } from "../../shared/dialogs";

export const query = signal("");
export const narrowNav = signal(true);
export const repositorySettingsProject = signal("");
export const targetRow = signal<string | null>(null);
export const returnFocus = signal<string | null>(null);
let origin: { id: string; query: string } | null = null;

export function updateSearch(value: string) {
  returnFocus.set(null);
  targetRow.set(null);
  query.set(value);
}

export function openSetting(page: SettingsPage, row?: string, from?: string) {
  repositorySettingsProject.set("");
  if (from) origin = { id: from, query: row ? query() : "" };
  returnFocus.set(null);
  narrowNav.set(false);
  targetRow.set(row ?? null);
  query.set("");
  setSettingsPage(page);
}

export function openRepositorySettings(projectId: string) {
  openSetting("source-control", "settings.repository.scope");
  repositorySettingsProject.set(projectId);
  setSettingsOpen(true);
}

export function backToSettingsNav() {
  targetRow.set(null);
  query.set(origin?.query ?? "");
  returnFocus.set(origin?.id ?? null);
  narrowNav.set(true);
}

export function closeSettings() {
  query.set("");
  origin = null;
  returnFocus.set(null);
  targetRow.set(null);
  narrowNav.set(true);
  setSettingsOpen(false);
}

export function revealAndFocus(view?: ViewRef) {
  view?.reveal({ vertical: "nearest", animated: false });
  view?.focus();
}

export function focusOnRequest(id: () => string, request: () => string | null) {
  const view = signal<ViewRef | undefined>(undefined);
  let handled: ViewRef | undefined;
  effect(() => {
    const target = request() === id() ? view() : undefined;
    if (target && target !== handled) revealAndFocus(target);
    handled = target;
  });
  return (ref: ViewRef) => view.set(ref);
}
