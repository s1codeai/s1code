import { t } from "nsh/i18n";
import { failureText } from "../../shared/failures";
import { environmentOf, isOnline } from "../../store/session";
import type { ReviewWriteResult } from "../../store/types";
import { showToast } from "../../ui/Toast";

export const forgeWritable = (envId: string) => isOnline(envId) && environmentOf(envId)?.sourceControlWrite === true;

export async function reviewWrite(write: () => Promise<ReviewWriteResult>, onHeadChanged?: () => void) {
  try {
    const result = await write();
    if (!result.error) return true;
    if (result.reason === "head_changed" && onHeadChanged) onHeadChanged();
    else showToast(() => failureText(result.error), { tone: "error" });
  } catch {
    showToast(() => t("pr.actionFailed"), { tone: "error" });
  }
  return false;
}
