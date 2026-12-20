import { t } from "nsh/i18n";
import { report } from "../../shared/feedback";
import { environmentOf, isOnline } from "../../store/session";
import type { ReviewWriteResult } from "../../store/types";
import { pressedSlot, type FailureSlot } from "../../ui/failure";

export const forgeWritable = (envId: string) => isOnline(envId) && environmentOf(envId)?.sourceControlWrite === true;

export async function reviewWrite(write: () => Promise<ReviewWriteResult>, onHeadChanged?: () => void, slot: FailureSlot | null = pressedSlot()) {
  try {
    const result = await write();
    if (!result.error) return true;
    if (result.reason === "head_changed" && onHeadChanged) onHeadChanged();
    else report({ ok: false, code: result.error }, undefined, slot);
  } catch (error) {
    console.error("Review write failed", error);
    report({ ok: false }, () => t("pr.actionFailed"), slot);
  }
  return false;
}
