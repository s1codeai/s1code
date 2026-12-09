import { signal } from "nsh";
import { setSettingsOpen } from "../../shared/dialogs";
import { environmentOf, LOCAL } from "../../store/session";
import { openSetting } from "../settings/navigation";

const chosen = signal(LOCAL);

export const settingsTarget = () => (environmentOf(chosen()) ? chosen() : LOCAL);
export const setSettingsTarget = (envId: string) => chosen.set(envId);

export function openSharing(envId: string) {
  chosen.set(envId);
  openSetting("sharing");
  setSettingsOpen(true);
}
