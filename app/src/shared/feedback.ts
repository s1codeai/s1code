import { Clipboard } from "nsh";
import { t } from "nsh/i18n";
import { revealPath } from "../store/threads";
import type { ActionResult, FailureCode } from "../store/types";
import { showToast } from "../ui/Toast";
import { failureText } from "./failures";

export type FailureWording = (code: FailureCode | null | undefined) => string;

export function report(result: ActionResult, wording: FailureWording = failureText) {
  if (!result.ok) showToast(() => wording(result.code));
}

export function reportAsync(pending: Promise<ActionResult>, wording: FailureWording = failureText): Promise<void> {
  return pending.then((result) => report(result, wording)).catch(() => showToast(() => failureText(null)));
}

function settingFailure(code: FailureCode | null | undefined): string {
  return code === "invalidParams" ? t("failure.invalidSetting") : failureText(code);
}

function settle(pending: Promise<ActionResult | void>, wording: FailureWording, onSaved: () => void) {
  pending.then((result) => {
    if (result && !result.ok) report(result, wording);
    else onSaved();
  }).catch(() => showToast(() => failureText(null)));
}

export function persist(pending: Promise<ActionResult | void>, wording: FailureWording = settingFailure) {
  settle(pending, wording, () => {});
}

export function saveSetting(pending: Promise<ActionResult | void>, wording: FailureWording = settingFailure) {
  settle(pending, wording, () => showToast(() => t("settings.saved")));
}

export function copyText(text: string) {
  Clipboard.writeText(text)
    .then((result) => showToast(() => (result === "failed" ? t("toast.copyFailed") : t("toast.copied"))))
    .catch(() => showToast(() => t("toast.copyFailed")));
}

export function reveal(path: string) {
  if (!revealPath(path)) showToast(() => t("toast.revealFailed"));
}
