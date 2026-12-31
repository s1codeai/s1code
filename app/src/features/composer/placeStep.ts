import type { UpdateProgress, UpdateRunView } from "../../store/types";

export type PlaceStep = "waiting" | "updating" | "restarting" | "failed" | "done" | undefined;
export type PlaceLink = "online" | "recovering" | "down";
export type PlaceSeen = { identity: unknown; step: PlaceStep; link: PlaceLink };

const steps: Record<UpdateProgress, PlaceStep> = {
  waiting: "waiting", ready: "waiting", downloading: "updating", restarting: "restarting", done: "done", failed: "failed",
};

export const updating = (step: PlaceStep) => step === "updating" || step === "restarting";

export function reportedStep(progress: UpdateProgress | null | undefined, phase: UpdateRunView["phase"] | undefined): PlaceStep {
  if (!progress) return undefined;
  return progress === "ready" && phase !== undefined && phase !== "ready" ? "updating" : steps[progress];
}

export function followPlace(before: PlaceSeen | undefined, now: PlaceSeen): PlaceSeen {
  const cut = before !== undefined && before.identity === now.identity && updating(before.step)
    && now.step === undefined && now.link === "recovering";
  return cut ? { ...now, step: "restarting" } : now;
}

export function placeOutcome(before: PlaceSeen, now: PlaceSeen): "updated" | "back" | "clear" | undefined {
  if (now.identity !== before.identity || now.link === "down") return "clear";
  if (updating(before.step) && (now.step === "done" || now.step === undefined)) return "updated";
  if (updating(now.step) || now.step === "failed") return "clear";
  return before.link === "down" && now.link === "online" ? "back" : undefined;
}
