import { persisted, strings } from "../../lib/persisted";
import { updates } from "../../store/updates";

const dismissed = persisted("update-notice-dismissals", [], strings);

export const updateNoticeShown = () => updates().updateKeys.some((key) => !dismissed().includes(key));

export const dismissUpdateNotice = () => dismissed.set(updates().updateKeys);
