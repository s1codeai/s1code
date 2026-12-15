import { persisted, strings } from "../../lib/persisted";
import { LOCAL } from "../../store/session";
import type { UpdateMachineView } from "../../store/types";
import { updates } from "../../store/updates";

const dismissed = persisted("update-notice-dismissals", [], strings);
const ignoredVersions = persisted("version-skew-dismissals", [], strings);
const versionKey = (machine: UpdateMachineView) => JSON.stringify([machine.envId, machine.current, updates().appVersion]);
const mismatch = (machine: UpdateMachineView) => machine.mismatch && !ignoredVersions().includes(versionKey(machine));

export function machineNotice(machine: UpdateMachineView): boolean {
  if (machine.action) return true;
  if (machine.skip === "alreadyUpdating") return false;
  if (machine.mismatch) return mismatch(machine);
  return machine.envId !== LOCAL && machine.updateAvailable;
}

export const versionMismatch = () => updates().machines.find(mismatch);

function noticeKeys() {
  const view = updates();
  const keys = [...view.updateKeys];
  if (view.appTarget && view.appUrl && !view.appCanInstall) keys.push(JSON.stringify(["manual", view.appTarget]));
  for (const machine of view.machines) {
    if (!machine.action && machineNotice(machine)) {
      keys.push(JSON.stringify([machine.envId, machine.current, machine.target]));
    }
  }
  return keys;
}

export const updateNoticeShown = () => noticeKeys().some((key) => !dismissed().includes(key));

export const dismissUpdateNotice = () => dismissed.set(noticeKeys());
