import { persisted, strings } from "../../lib/persisted";
import type { UpdateMachineView } from "../../store/types";
import { updates } from "../../store/updates";

const dismissed = persisted("update-notice-dismissals", [], strings);
const ignoredVersions = persisted("version-skew-dismissals", [], strings);
const versionKey = (machine: UpdateMachineView) => JSON.stringify([machine.envId, machine.current, updates().appVersion]);
const mismatch = (machine: UpdateMachineView) => machine.mismatch && !ignoredVersions().includes(versionKey(machine));

export const versionMismatch = () => updates().machines.find(mismatch);

function noticeKeys() {
  const view = updates();
  const keys = [...view.updateKeys];
  if (view.appTarget && view.appUrl && !view.appCanInstall) keys.push(JSON.stringify(["manual", view.appTarget]));
  for (const machine of view.machines) {
    if (mismatch(machine) && !machine.action) keys.push(versionKey(machine));
  }
  return keys;
}

export const updateNoticeShown = () => noticeKeys().some((key) => !dismissed().includes(key));

export const dismissUpdateNotice = () => dismissed.set(noticeKeys());
