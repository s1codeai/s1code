import { signal } from "nsh";
import { setSettingsOpen } from "../../shared/dialogs";
import { LOCAL } from "../../store/session";
import { openSetting } from "../settings/navigation";

export const sharingTarget = signal(LOCAL);

export function openSharing(envId: string) {
  sharingTarget.set(envId);
  openSetting("sharing");
  setSettingsOpen(true);
}
