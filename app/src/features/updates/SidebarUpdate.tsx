import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { joinParts } from "../../i18n/format";
import { InteractiveHoverCard } from "../../ui/InteractiveHoverCard";
import { isNarrow } from "../../ui/layout";
import { Pop } from "../../ui/motion";
import { floating, menuInset, roundTrigger } from "../../ui/styles";
import { UpdateMark } from "../../ui/UpdateMark";
import { updateAction } from "./actions";
import { updateNoticeShown } from "./notice";
import { noticeTargets, runClock, runText, slowMachine, visibleUpdateRun } from "./progress";
import { updatedNotice } from "./results";
import { UpdatedStrip } from "./Updated";
import { UpdatePanel } from "./UpdatePanel";

export { visibleUpdateRun } from "./progress";

export function FloatingUpdate(props: { shown: boolean; sidebarHidden: boolean }) {
  const button = () => props.shown && visibleUpdateRun() !== undefined;
  const strip = () => props.sidebarHidden && updatedNotice() !== null;
  return (
    <If when={button() || strip()}>
      <View class="@container absolute inset-x-4 bottom-20 flex-row items-center justify-end gap-2" style={{ pointerEvents: "box-none" }}>
        <If when={strip()}><UpdatedStrip raised /></If>
        <If when={button()}>
          <Pop testID="updates-floating" class={`rounded-full shadow-md ${menuInset} ${floating}`}>
            <UpdateControl />
          </Pop>
        </If>
      </View>
    </If>
  );
}

function UpdateControl() {
  const now = runClock();
  const action = computed(updateAction);
  const phase = () => visibleUpdateRun()?.phase;
  const label = () => action().main ? action().label : t("updates.view");
  const detail = () => {
    const run = visibleUpdateRun();
    if (run) return runText(run, now(), slowMachine(run, now()));
    return joinParts(noticeTargets()) || label();
  };
  return (
    <View class="relative shrink-0 self-center" testID={visibleUpdateRun() ? "updates-capsule" : undefined}>
      <View testID={phase() === "ready" ? "updates-ready" : undefined}>
        <InteractiveHoverCard
          label={action().busy ? detail() : label()}
          size="large"
          testID="sidebar-updates"
          cardID="updates-card"
          placement="top"
          offset={8}
          delay={250}
          hoverCorridor
          triggerClass={roundTrigger}
          onPointerPress={isNarrow() || !action().main ? undefined : action().press}
          trigger={<UpdateMark icon={action().main ? action().icon : "info"} active={action().busy === true} failed={phase() === "finished"} />}
        >
          {(close, first) => <UpdatePanel close={close} first={first} />}
        </InteractiveHoverCard>
      </View>
    </View>
  );
}

export function SidebarUpdate() {
  return (
    <If when={visibleUpdateRun() || (updateNoticeShown() && !updatedNotice())}>
      <UpdateControl />
    </If>
  );
}
