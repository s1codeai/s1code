import { computed } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../../lib/reactive";
import { nothingSaved, snapshotResource } from "../../../lib/snapshot";
import { generateReviewGuide, readReviewGuide, reviewGuideRuns } from "../../../store/reviewGuides";
import { agentsIn, environmentOf, settingsIn } from "../../../store/session";
import type { ForgeTargetView, GuideFailure } from "../../../store/types";
import { pressedSlot } from "../../../ui/failure";
import { report } from "../../../shared/feedback";
import { reviewEntryKey } from "../targets";

export function guideKey(target: ForgeTargetView) {
  return reviewEntryKey({ kind: "pullRequests", target, url: "" });
}

const failures: Record<GuideFailure, () => string> = {
  headChanged: () => t("guide.failure.changed"),
  readChange: () => t("guide.failure.read"),
  invalidGuide: () => t("guide.failure.invalid"),
  generation: () => t("guide.failure.generate"),
  save: () => t("guide.failure.save"),
};

export function useGuideWriter(
  props: { target: ForgeTargetView },
  readKey: () => string,
  online: () => boolean,
) {
  const enabled = () => settingsIn(props.target.envId).reviewGuidesEnabled;
  const allowed = () => enabled() && environmentOf(props.target.envId)?.manageLinks === true;
  const key = computed(() => guideKey(props.target));
  const observed = computed(() => reviewGuideRuns(props.target.envId).find((run) => guideKey(run.target) === key()));
  const source = computed(() => {
    if (!enabled()) return null;
    const available = agentsIn(props.target.envId).filter((a) => a.available && a.textModel).map((a) => a.agentId);
    return JSON.stringify([readKey(), observed()?.startedAt, observed()?.status, available]);
  });
  const data = snapshotResource(source, nothingSaved, () => readReviewGuide(props.target), { online, scope: key });
  const current = () => source() && !data.error() ? data() : undefined;
  const guide = () => current()?.guide;
  const run = () => observed() ?? current()?.run;
  const stale = () => !!guide() && !!current()?.currentHeadSha && guide()?.headSha !== current()?.currentHeadSha;
  const failure = () => {
    const reason = run()?.failure;
    return reason && run()?.headSha === current()?.currentHeadSha ? failures[reason]() : null;
  };
  const unavailable = () => !!current() && !current()?.error && !current()?.canGenerate;
  const writingHead = () => run()?.status === "running" && run()?.headSha === current()?.currentHeadSha;
  const blocked = () => writingHead() || !source() || unavailable() || !current()?.currentHeadSha;
  const write = task(async () => {
    if (!allowed() || blocked()) return;
    const slot = pressedSlot();
    const result = await generateReviewGuide(props.target);
    if (result.error) report({ ok: false }, () => result.reason === "no_text_generator" ? t("guide.noProvider") : t("guide.failed"), slot);
    if (result.run?.status !== "running") data.refetch();
  });
  const running = () => write.busy() || writingHead();
  const disabled = () => write.busy() || blocked();
  return { allowed, guide, failure, write, running, disabled, unavailable, stale,
    loading: data.loading, retry: data.refetch, error: () => !source() || !!current()?.error || !!data.error(),
  };
}

export type GuideWriter = ReturnType<typeof useGuideWriter>;
