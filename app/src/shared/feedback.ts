import { Clipboard, signal } from "nsh";
import { t } from "nsh/i18n";
import { pending } from "../lib/timers";
import { revealPath } from "../store/threads";
import type { ActionResult, FailureCode } from "../store/types";
import { pressedSlot, type FailureSlot } from "../ui/failure";
import { failureText } from "./failures";

export type FailureWording = (code: FailureCode | null | undefined, detail?: string | null) => string;

export function report(result: ActionResult, wording: FailureWording = failureText, slot: FailureSlot | null = pressedSlot()) {
  if (result.ok) return;
  if (slot) slot.show(() => wording(result.code, result.detail));
  else console.error("Action failed", result.code ?? "unknown", result.detail ?? "");
}

export function reportAsync(pending: Promise<ActionResult>, wording: FailureWording = failureText): Promise<void> {
  const slot = pressedSlot();
  return pending.then((result) => report(result, wording, slot)).catch((error: unknown) => {
    console.error("Action failed", error);
    slot?.show(() => wording(null));
  });
}

function settingFailure(code: FailureCode | null | undefined): string {
  return code === "invalidParams" ? t("failure.invalidSetting") : failureText(code);
}

export function persist(pending: Promise<ActionResult | void>, wording: FailureWording = settingFailure) {
  return reportAsync(pending.then((result) => result ?? { ok: true }), wording);
}

const COPIED_MS = 1500;

function writeClipboard(text: string): Promise<boolean> {
  return Clipboard.writeText(text).then((result) => result !== "failed").catch(() => false);
}

export function copyFailed() {
  console.error("Could not copy to the clipboard");
}

export function copyText(text: string) {
  void writeClipboard(text).then((ok) => {
    if (!ok) copyFailed();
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
    if (!shown) console.error("Could not reveal the path");
  });
}
