import { View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { joinParts } from "../../i18n/format";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { MachineMark } from "../../shared/MachineMark";
import { failureSlot, pressing } from "../../ui/failure";
import { Icon } from "../../ui/Icon";
import { InteractiveHoverCard } from "../../ui/InteractiveHoverCard";
import { contextTriggerFrame } from "../../ui/Menu";
import { Shimmer, Swap } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { CapsuleControls, classes, pressScale, type Tone, contextFill } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { UpdateDetails } from "../updates/SidebarUpdate";
import type { PlaceStatus } from "./placeStatus";

const tones: Record<PlaceStatus["state"], Tone> = { updating: "2", offline: "warning", failed: "destructive", done: "2" };

export function StatusMark(props: { envId: string; status: PlaceStatus }) {
  return (
    <If when={props.status.state === "updating"} else={
      <If when={props.status.state === "offline"} else={
        <Icon name={props.status.state === "done" ? "check" : "alert-circle"} size={14} tone={props.status.state === "done" ? "success" : "destructive"} />
      }>
        <EnvIndicator envId={props.envId} />
      </If>
    }>
      <MachineMark envId={props.envId} percent={props.status.percent} />
    </If>
  );
}

export function StatusText(props: { status: PlaceStatus; tone?: Tone }) {
  const tone = () => props.tone ?? tones[props.status.state];
  return (
    <View class="shrink-0 flex-row items-center gap-1">
      <Shimmer active={props.status.state === "updating"} value={props.status.text}
        glow={<Txt size="small" tone="1" lines={1}>{props.status.text}</Txt>}>
        <Txt size="small" tone={props.status.state === "updating" ? "3" : tone()} lines={1}>{props.status.text}</Txt>
      </Shimmer>
      <If when={props.status.percent}>
        {(percent) => <Txt size="small" tone="2" lines={1} tabular>{t("updates.percent", { percent: Math.round(percent()) })}</Txt>}
      </If>
    </View>
  );
}

export function PlaceLabel(props: { envId: string; name: string; scratch: boolean; status?: PlaceStatus; identity?: unknown; testID?: string }) {
  const capsule = CapsuleControls();
  const failure = failureSlot();
  const frame = () => contextTriggerFrame(capsule);
  const label = () => joinParts([props.name, props.status?.text ?? ""]);
  const tip = () => failure.text() ?? props.status?.tip;
  const tooltip = () => {
    const text = tip();
    return text ? <Tip label={text} placement="top" /> : undefined;
  };
  const content = () => (
    <>
      <Swap value={props.status?.state} identity={props.identity} class="shrink-0">
        <If when={props.status} else={
          <If when={props.scratch} else={<EnvIndicator envId={props.envId} />}>
            <Icon name="chat" size={14} tone="3" />
          </If>
        }>
          {(status) => <StatusMark envId={props.envId} status={status()} />}
        </If>
      </Swap>
      <Txt size="small" tone="3" lines={1} shrink middle>{props.name}</Txt>
      <If when={props.status}>
        {(status) => (
          <Swap value={status().text} identity={props.identity} class="shrink-0">
            <StatusText status={status()} />
          </Swap>
        )}
      </If>
    </>
  );
  const pressable = (status: () => PlaceStatus) => (
    <If when={status().onPress} else={
      <View testID="env-notice" accessibilityLabel={label()} accessibilityHint={tip()} tooltip={tooltip()} class={frame()}>{content()}</View>
    }>
      {(press) => (
        <Pressable testID="env-notice" shape="context" label={label()} description={tip()} tooltip={tooltip()} onPress={() => pressing(failure, press())}>
          <View class={frame()}>{content()}</View>
        </Pressable>
      )}
    </If>
  );
  return (
    <View testID={props.testID} class={placeSlot(props.status !== undefined)}>
      <If when={props.status} else={<View class={frame()}>{content()}</View>}>
        {(status) => (
          <If when={status().updateCard} else={pressable(status)}>
            <InteractiveHoverCard label={label()} size="large" testID="env-notice" cardID="place-update-card" placement="top" align="start" offset={8}
              delay={250} hoverCorridor triggerClass={classes(contextFill, pressScale, frame())} onPointerPress={status().onPress} trigger={content()}>
              {(close, first) => <UpdateDetails close={close} first={first} />}
            </InteractiveHoverCard>
          </If>
        )}
      </If>
    </View>
  );
}

export const placeSlot = (busy: boolean) => `min-w-0 ${busy ? "max-w-[70%]" : "max-w-[40%]"} shrink-0 flex-row`;

export const BranchSlot = (props: { children: JSX.Element }) => <View class="min-w-0 max-w-[60%] shrink flex-row items-center">{props.children}</View>;
