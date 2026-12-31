import { computed, signal } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration } from "../../../i18n/format";
import { task, watch } from "../../../lib/reactive";
import { failureText } from "../../../shared/failures";
import { loadTurn } from "../../../store/threads";
import type { ActionResult } from "../../../store/types";
import { errorStatus, StatusLine } from "../../../ui/Status";
import { toggleExpanded } from "../../thread/expanded";
import { turnKey } from "../../thread/rows";
import { scopedTestId, ThreadScopeContext } from "../../thread/scope";
import { StepLine } from "../../thread/StepLine";
import type { Steps } from "./rows";

export function Ended(props: { stoppedAfterMs?: number; steps?: Steps }) {
  const scope = ThreadScopeContext();
  const stopped = () => props.stoppedAfterMs !== undefined;
  const steps = () => (props.steps?.open ? t("workstream.lead.hideSteps") : t("workstream.lead.showSteps"));
  return (
    <StepLine testID={scopedTestId(scope, "ended")} open={props.steps?.open === true}
      text={{ verb: stopped() ? t("step.stopped") : steps(), object: stopped() ? formatDuration(props.stoppedAfterMs ?? 0) : undefined, live: false, expandable: !!props.steps }}
      onToggle={props.steps ? () => toggleExpanded(scope.threadId(), turnKey(props.steps?.turnId ?? "")) : undefined} />
  );
}

export function StepsOnDemand(props: { turnId: string }) {
  const scope = ThreadScopeContext();
  const failed = signal<string | null>(null);
  const none = signal(false);
  const load = task(async () => {
    const [envId, threadId] = [scope.envId(), scope.threadId()];
    if (!envId || !threadId) return;
    failed.set(null);
    const result = await loadTurn({ envId, threadId }, props.turnId).catch((): ActionResult => ({ ok: false }));
    if (result.ok) none.set(true);
    else failed.set(failureText(result.code, result.detail));
  });
  watch(computed(() => props.turnId), () => void load());
  return (
    <If when={failed()} else={
      <StepLine testID={scopedTestId(scope, "steps-loading")} active={!none()}
        text={{ verb: none() ? t("workstream.lead.noSteps") : t("workstream.lead.loadingSteps"), live: !none(), expandable: false }} />
    }>
      {(reason) => <StatusLine status={errorStatus(reason())} multiline />}
    </If>
  );
}
