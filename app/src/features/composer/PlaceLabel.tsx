import { View, type JSX } from "nsh";
import { joinParts } from "../../i18n/format";
import { MachineMark, type MachinePose } from "../../shared/MachineMark";
import { failureSlot, pressing } from "../../ui/failure";
import { InteractiveHoverCard } from "../../ui/InteractiveHoverCard";
import { contextTriggerFrame } from "../../ui/Menu";
import { Swap } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { CapsuleControls, classes, contextFill, type Tone } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { UpdatePanel } from "../updates/UpdatePanel";
import type { PlaceStatus } from "./placeStatus";

const tones: Record<PlaceStatus["state"], Tone> = { updating: "2", offline: "warning", failed: "destructive", done: "2" };
const poses: Record<PlaceStatus["state"], MachinePose> = { updating: "updating", offline: "rest", failed: "failed", done: "done" };

export function machinePose(status: PlaceStatus | undefined): MachinePose {
  if (!status) return "rest";
  return status.restarting ? "restarting" : poses[status.state];
}

export const placeNote = (status: PlaceStatus | undefined) => status?.iconOnly ? undefined : status;

export function StatusText(props: { status: PlaceStatus }) {
  return <Txt size="small" tone={tones[props.status.state]} lines={1}>{props.status.text}</Txt>;
}

export function PlaceLabel(props: { envId: string; name: string; scratch: boolean; status?: PlaceStatus; identity?: unknown; testID?: string }) {
  const capsule = CapsuleControls();
  const failure = failureSlot();
  const frame = () => `${contextTriggerFrame(capsule)} w-full`;
  const label = () => joinParts([props.name, props.status?.text ?? ""]);
  const tip = () => failure.text() ?? props.status?.tip;
  const tooltip = () => {
    const text = tip();
    return text ? <Tip label={text} placement="top" /> : undefined;
  };
  const pressable = (status: () => PlaceStatus) => (
    <If when={status().onPress} else={
      <View testID="env-notice" accessibilityLabel={label()} accessibilityHint={tip()} tooltip={tooltip()} class={frame()} />
    }>
      {(press) => (
        <Pressable testID="env-notice" shape="context" label={label()} description={tip()} tooltip={tooltip()} onPress={() => pressing(failure, press())}>
          <View class={frame()} />
        </Pressable>
      )}
    </If>
  );
  return (
    <View testID={props.testID} class={`group relative ${placeSlot(placeNote(props.status) !== undefined)}`}>
      <If when={props.status}>
        {(status) => (
          <View class="absolute inset-0">
            <If when={status().updateCard} else={pressable(status)}>
              <InteractiveHoverCard label={label()} size="medium" testID="env-notice" cardID="place-update-card" placement="top" align="start" offset={8}
                delay={250} hoverCorridor triggerClass={classes(contextFill, frame())} onPointerPress={status().onPress} trigger={<View />}>
                {(close, first) => <UpdatePanel close={close} first={first} />}
              </InteractiveHoverCard>
            </If>
          </View>
        )}
      </If>
      <View class={`transition-transform duration-150 ease-out motion-reduce:scale-100 ${contextTriggerFrame(capsule)}`}
        classList={{ "pointer-events-none": props.status !== undefined, "group-active:scale-[0.97]": props.status?.onPress !== undefined }} accessibilityElementsHidden={props.status !== undefined}>
        <MachineMark envId={props.envId} pose={machinePose(props.status)} percent={props.status?.percent} scratch={props.scratch} identity={props.identity} tip />
        <Txt size="small" tone="3" lines={1} shrink middle>{props.name}</Txt>
        <If when={placeNote(props.status)}>
          {(status) => (
            <Swap value={status().text} identity={props.identity} class="shrink-0">
              <StatusText status={status()} />
            </Swap>
          )}
        </If>
      </View>
    </View>
  );
}

export const placeSlot = (busy: boolean) => `min-w-0 ${busy ? "max-w-[70%]" : "max-w-[40%]"} shrink-0 flex-row`;

export const BranchSlot = (props: { children: JSX.Element }) => <View class="min-w-0 max-w-[60%] shrink flex-row items-center">{props.children}</View>;
