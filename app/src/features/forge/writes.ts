import { t } from "nsh/i18n";
import { report } from "../../shared/feedback";
import { environmentOf, isOnline } from "../../store/session";
import type { ForgeTargetView, ReviewWriteResult } from "../../store/types";
import { writeFailure } from "./failures";
import { pressedSlot, type FailureSlot } from "../../ui/failure";
import { logShownFailure } from "../../lib/problems";

export const forgeWritable = (envId: string) => isOnline(envId) && environmentOf(envId)?.sourceControlWrite === true;

export type ReviewOutcome = { kind: "ok" | "changed" | "unknown" } | { kind: "rejected"; message: string };

export async function runReviewWrite(write: () => Promise<ReviewWriteResult>, target?: ForgeTargetView): Promise<ReviewOutcome> {
  try {
    const result = await write();
    if (!result.error) return { kind: "ok" };
    if (result.reason === "head_changed") return { kind: "changed" };
    if (result.error === "disconnected" || result.error === "requestTimeout") return { kind: "unknown" };
    return { kind: "rejected", message: writeFailure(result, target) };
  } catch (error) {
    logShownFailure("Review write outcome unknown", error);
    return { kind: "unknown" };
  }
}

export async function reviewWrite(write: () => Promise<ReviewWriteResult>, onHeadChanged?: () => void, slot: FailureSlot | null = pressedSlot()) {
  const result = await runReviewWrite(write);
  if (result.kind === "ok") return true;
  switch (result.kind) {
    case "changed":
      if (onHeadChanged) onHeadChanged();
      else report({ ok: false }, () => t("pr.headChanged"), slot);
      break;
    case "unknown": report({ ok: false }, () => t("pr.resultUnknown"), slot); break;
    case "rejected": report({ ok: false }, () => result.message, slot); break;
  }
  return false;
}
