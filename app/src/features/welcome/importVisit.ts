import { batch, signal } from "nsh";
import { setDrawerOpen, setSettingsOpen } from "../../shared/dialogs";
import { setSettingsTarget } from "../environments/target";
import { closeSettings, openSetting } from "../settings/navigation";

export type ImportVisit = { envId: string };

const visit = signal<ImportVisit | null>(null);
export const importVisit = () => visit();
export const importing = signal(false);

export function openImport(envId: string) {
  batch(() => {
    closeSettings();
    setDrawerOpen(false);
    visit.set({ envId });
  });
}

export function leaveImport(current: ImportVisit, back: boolean) {
  if (visit() !== current) return;
  batch(() => {
    visit.set(null);
    if (!back) return;
    setSettingsTarget(current.envId);
    openSetting("projects");
    setSettingsOpen(true);
  });
}
