import { Clipboard, signal } from "nsh";
import { t } from "nsh/i18n";
import { pending } from "../lib/timers";
import { revealPath } from "../store/threads";
import type { ActionResult, FailureCode } from "../store/types";
import { showToast } from "../ui/Toast";
import { failureText } from "./failures";

function failed() {
  showToast(() => failureText(null), { tone: "error" });
}

export type FailureWording = (code: FailureCode | null | undefined, detail?: string | null) => string;

export function report(result: ActionResult, wording: FailureWording = failureText) {
  if (!result.ok) showToast(() => wording(result.code, result.detail), { tone: "error" });
}

export function reportAsync(pending: Promise<ActionResult>, wording: FailureWording = failureText): Promise<void> {
  return pending.then((result) => report(result, wording)).catch(() => failed());
}

function settingFailure(code: FailureCode | null | undefined): string {
  return code === "invalidParams" ? t("failure.invalidSetting") : failureText(code);
}

export function persist(pending: Promise<ActionResult | void>, wording: FailureWording = settingFailure) {
  return pending.then((result) => {
    if (result && !result.ok) report(result, wording);
  }).catch(() => failed());
}

const COPIED_MS = 1500;

function writeClipboard(text: string): Promise<boolean> {
  return Clipboard.writeText(text).then((result) => result !== "failed").catch(() => false);
}

export function copyFailed() {
  showToast(() => t("toast.copyFailed"), { tone: "error", key: "copy" });
}

export function copyText(text: string) {
  void writeClipboard(text).then((ok) => {
    if (ok) showToast(() => t("toast.copied"), { tone: "success", key: "copy" });
    else copyFailed();
  });
}

export type CopyFeedback = { copied: () => boolean; copy: (text: string) => void };

export function copyFeedback(): CopyFeedback {
  const copied = signal(false);
  const reset = pending();
  return {
    copied,
    copy(text) {
      void writeClipboard(text).then((ok) => {
        if (!ok) return copyFailed();
        copied.set(true);
        reset.after(COPIED_MS, () => copied.set(false));
      });
    },
  };
}

export function reveal(path: string) {
  void revealPath(path).then((shown) => {
    if (!shown) showToast(() => t("toast.revealFailed"), { tone: "error" });
  });
}
