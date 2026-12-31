import { Clipboard, signal } from "nsh";
import { t } from "nsh/i18n";
import { logProblem, logShownFailure, onProblem, problemText, type Problem } from "../lib/problems";
import { pending } from "../lib/timers";
import { PreferenceError } from "../lib/persisted";
import { revealPath } from "../store/threads";
import type { ActionResult, FailureCode } from "../store/types";
import { pressedSlot, type FailureSlot } from "../ui/failure";
import { showNotice } from "../ui/TopNotice";
import { failureText } from "./failures";
import { tn } from "../i18n/format";
import { noticeCopied, noticeFailed, type CopiedThing } from "./notices";

export type FailureWording = (code: FailureCode | null | undefined, detail?: string | null) => string;

export function report(result: ActionResult, wording: FailureWording = failureText, slot: FailureSlot | null = pressedSlot()) {
  if (result.ok) return;
  const reason = () => wording(result.code, result.detail);
  if (slot?.live()) return slot.show(reason);
  logShownFailure("Action failed", result.code ?? "unknown", result.detail ?? "");
  noticeFailed(reason);
}

export function reportAsync(pending: Promise<ActionResult>, wording: FailureWording = failureText): Promise<void> {
  const slot = pressedSlot();
  return pending.then((result) => report(result, wording, slot)).catch((error: unknown) => {
    logShownFailure("Action failed", error);
    report({ ok: false }, error instanceof PreferenceError ? () => t("settings.saveDeviceFailed") : wording, slot);
  });
}

export function inBackground(what: string, pending: Promise<ActionResult>) {
  void pending.then((result) => {
    if (!result.ok && result.code !== "disconnected") logProblem(what, result.code ?? "unknown", result.detail ?? "");
  }).catch((error: unknown) => logProblem(what, error));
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

export function copyText(text: string, what: CopiedThing | null) {
  void writeClipboard(text).then((ok) => {
    if (!ok) noticeFailed(() => t("notice.copyFailed"));
    else if (what) noticeCopied(what);
  });
}

export type CopyFeedback = { copied: () => boolean; copy: (text: string) => void };

export function copyFeedback(): CopyFeedback {
  const copied = signal(false);
  const reset = pending();
  return {
    copied,
    copy(text) {
      const slot = pressedSlot();
      void writeClipboard(text).then((ok) => {
        if (!ok) return report({ ok: false }, () => t("notice.copyFailed"), slot);
        copied.set(true);
        reset.after(COPIED_MS, () => copied.set(false));
      });
    },
  };
}

export function reveal(path: string) {
  void reportAsync(revealPath(path).then((ok) => ({ ok })), () => t("notice.revealFailed"));
}

export function watchProblems() {
  let untold: Problem[] = [];
  const copy = () => {
    if (untold.length > 0) copyText(problemText(untold), "details");
    untold = [];
  };
  onProblem((problem) => {
    untold.push(problem);
    showNotice({
      kind: "problem",
      key: "problem",
      icon: "alert-circle",
      text: (count) => tn("notice.problem", count),
      action: () => t("notice.copyDetails"),
      parts: [{ act: copy, gone: () => { untold = []; } }],
    });
  });
}
