import { computed, resource, signal } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../../lib/reactive";
import { toggleWorkbenchMaximized, workbenchIsMaximized } from "../../../shared/panes";
import { generateReviewGuide, readReviewGuide, reviewGuideRuns } from "../../../store/reviewGuides";
import { agentsIn, environmentOf, settingsIn } from "../../../store/session";
import type { ForgeTargetView, GuideFailure } from "../../../store/types";
import { showToast } from "../../../ui/Toast";
import { selectSection } from "../../workbench/pullRequestStatus";
import { reviewEntryKey } from "../targets";

export function guideKey(target: ForgeTargetView) {
  return reviewEntryKey({ kind: "pullRequests", target, url: "" });
}

export const shownGuide = signal<string | null>(null);

const failures: Record<GuideFailure, () => string> = {
  headChanged: () => t("guide.failure.changed"),
  readChange: () => t("guide.failure.read"),
  invalidGuide: () => t("guide.failure.invalid"),
  generation: () => t("guide.failure.generate"),
  save: () => t("guide.failure.save"),
};

export function useGuideWriter(
  props: { target: ForgeTargetView; scopeKey: string; onMaximize?: () => void },
  readKey: () => string | null,
  active: () => boolean,
) {
  const enabled = () => settingsIn(props.target.envId).reviewGuidesEnabled;
  const allowed = () => enabled() && environmentOf(props.target.envId)?.manageLinks === true;
  const key = computed(() => guideKey(props.target));
  const observed = computed(() => reviewGuideRuns(props.target.envId).find((run) => guideKey(run.target) === key()));
  const source = computed(() => {
    if (!enabled() || !readKey()) return null;
    const available = agentsIn(props.target.envId).filter((a) => a.available && a.textModel).map((a) => a.agentId);
    return JSON.stringify([readKey(), observed()?.startedAt, observed()?.status, available]);
  });
  const data = resource(source, () => readReviewGuide(props.target));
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
    if (!guide()) selectSection(props.scopeKey, "guide");
    const result = await generateReviewGuide(props.target);
    if (result.error) {
      showToast(() => result.reason === "no_text_generator" ? t("guide.noProvider") : t("guide.failed"), { tone: "error" });
    }
    if (result.run?.status !== "running") data.refetch();
  });
  const running = () => write.busy() || writingHead();
  const disabled = () => write.busy() || blocked();
  watch(computed(() => active() ? key() : null), (visible) => {
    if (!visible) return;
    shownGuide.set(visible);
    if (props.onMaximize) props.onMaximize();
    else if (!workbenchIsMaximized()) toggleWorkbenchMaximized();
    return () => { if (shownGuide() === visible) shownGuide.set(null); };
  });
  return { allowed, guide, failure, write, running, disabled, unavailable, stale,
    loading: data.loading, retry: data.refetch, error: () => !source() || !!current()?.error || !!data.error(),
  };
}

export type GuideWriter = ReturnType<typeof useGuideWriter>;
