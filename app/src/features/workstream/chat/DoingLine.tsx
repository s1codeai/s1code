import { signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { sustained, watch } from "../../../lib/reactive";
import { pending } from "../../../lib/timers";
import { approvalsFor } from "../../../store/session";
import { control } from "../../../ui/control";
import { motionEnabled, Shimmer, Swap } from "../../../ui/motion";
import { PickBadge, plainLook } from "../../../ui/PickIcon";
import { focusRing } from "../../../ui/styles";
import { breath, Txt } from "../../../ui/Txt";
import { toggleExpanded } from "../../thread/expanded";
import { type Gap, turnKey } from "../../thread/rows";
import { scopedTestId, ThreadScopeContext } from "../../thread/scope";
import { asksInChat } from "../asks";
import { createPace, type Doing, type Work } from "./doing";
import type { Steps } from "./rows";

const HOLD_MS = 400;

const words: Record<Work, () => string> = {
  thinking: () => t("workstream.lead.doing.thinking"),
  reading: () => t("workstream.lead.doing.reading"),
  editing: () => t("workstream.lead.doing.editing"),
  running: () => t("workstream.lead.doing.running"),
  researching: () => t("workstream.lead.doing.researching"),
  looking: () => t("workstream.lead.doing.looking"),
  delegating: () => t("workstream.lead.doing.delegating"),
  writing: () => t("workstream.lead.doing.writing"),
  using: () => t("workstream.lead.doing.using"),
  compacting: () => t("step.compacting"),
};

function pacedWork(turnId: () => string, doing: () => Doing) {
  const pace = createPace();
  const next = pending();
  const read = () => {
    const { work, again } = pace(untracked(turnId), untracked(doing), Date.now());
    if (again) next.after(again, () => shown.set(read()));
    else next.cancel();
    return work;
  };
  const shown = signal<Work>(read());
  watch(() => [turnId(), doing()] as const, () => shown.set(read()));
  return () => shown();
}

export function DoingLine(props: { turnId: string; doing: Doing; lead: Gap; hold: boolean; steps?: Steps }) {
  const scope = ThreadScopeContext();
  const work = pacedWork(() => props.turnId, () => props.doing);
  const rested = sustained(() => props.hold, HOLD_MS);
  const docked = () => !asksInChat(scope.thread()) && approvalsFor(scope.threadId(), scope.envId()).length > 0;
  const shown = () => (!props.hold || rested()) && !docked();
  const word = () => words[work()]();
  const toggle = () => {
    if (props.steps) toggleExpanded(scope.threadId(), turnKey(props.steps.turnId));
  };
  return (
    <If when={shown()}>
      <View class="flex-row" style={{ paddingTop: props.lead }}>
        <View role="button" focusable={!!props.steps} disabled={!props.steps} testID={scopedTestId(scope, "status")} accessibilityLabel={word()}
          accessibilityState={{ expanded: props.steps?.open === true }} class={`min-w-0 flex-row items-center gap-2.5 pr-1 ${control[24].height} ${control[24].corner} ${focusRing}`} onPress={toggle}>
          <View class="shrink-0" style={motionEnabled() ? breath : undefined}><PickBadge look={scope.thread()?.workstream ?? plainLook} size={24} /></View>
          <Swap value={work()} identity={props.turnId} class="min-w-0 shrink">
            <Shimmer active value={word()} class="min-w-0 shrink" glow={<Txt size="step" tone="1" lines={1} shrink>{word()}</Txt>}>
              <Txt size="step" tone="3" lines={1} shrink>{word()}</Txt>
            </Shimmer>
          </Swap>
        </View>
      </View>
    </If>
  );
}
