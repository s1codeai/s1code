import { signal } from "nsh";
import { Client } from "s1-native";
import type { ForgeTargetView, GuideRunView } from "./types";
import { eachEnvironment } from "./session";

const runs = signal<Record<string, GuideRunView[]>>({});
export const reviewGuideRuns = (envId: string) => runs()[envId] ?? [];
export const readReviewGuide = (target: ForgeTargetView) => Client.forgePullRequestReviewGuide(target);
export const generateReviewGuide = (target: ForgeTargetView) => Client.forgePullRequestGenerateReviewGuide(target);

export function watchReviewGuides(finished: (run: GuideRunView) => void) {
  return eachEnvironment((envId) => {
    const update = (next: GuideRunView[]) => runs.update((current) => ({ ...current, [envId]: next }));
    update(Client.reviewGuideRuns(envId).runs);
    const stop = Client.onReviewGuideRuns(envId, (change) => {
      update(change.runs);
      for (const run of change.finished) finished(run);
    });
    return () => {
      stop();
      runs.update((current) => Object.fromEntries(Object.entries(current).filter(([id]) => id !== envId)));
    };
  });
}
