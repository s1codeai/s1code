import { View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { failureSlot, pressing, type FailureSlot } from "./failure";
import { Icon } from "./Icon";
import { IconButton } from "./IconButton";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { motionEnabled, Presence, Spinner, Swap } from "./motion";
import { classes, focusRing, type Tone } from "./styles";
import { Tip } from "./Tip";
import { breath, Txt } from "./Txt";

export const DONE_MS = 1_400;

export type ChipState = "reply" | "action" | "warning" | "busy" | "failed" | "done";

export type NoticeChip = {
  id: string;
  state: ChipState;
  icon?: IconName;
  label: string;
  note?: string;
  tip?: string;
  testID?: string;
  disabled?: boolean;
  onPress?: () => void;
  dismiss?: { label: string; onPress: () => void };
};

type ChipLook = { frame: string; press: string; text: Tone; icon: Tone };

const looks: Record<ChipState, ChipLook> = {
  reply: { frame: "border-transparent bg-ink", press: "hover:opacity-85 active:opacity-75", text: "on-ink", icon: "on-ink" },
  action: { frame: "border-line-2 bg-background", press: "hover:bg-surface-2 active:bg-surface-3", text: "2", icon: "3" },
  warning: { frame: "border-warning/35 bg-background", press: "hover:bg-surface-2 active:bg-surface-3", text: "warning", icon: "warning" },
  busy: { frame: "border-line-2 bg-background", press: "hover:bg-surface-2 active:bg-surface-3", text: "3", icon: "3" },
  failed: { frame: "border-destructive/35 bg-background", press: "hover:bg-surface-2 active:bg-surface-3", text: "destructive", icon: "destructive" },
  done: { frame: "border-line-2 bg-background", press: "", text: "2", icon: "success" },
};

const marks: Partial<Record<ChipState, IconName>> = { failed: "alert-circle", done: "check" };

function Lead(props: { chip: NoticeChip; state: ChipState }) {
  const icon = () => marks[props.state] ?? props.chip.icon;
  return (
    <If when={props.state !== "reply"} else={
      <View class="size-3.5 shrink-0 items-center justify-center">
        <View class="size-1.5 rounded-full bg-on-ink" style={motionEnabled() ? breath : undefined} />
      </View>
    }>
      <If when={props.state !== "busy"} else={<Spinner tone={looks.busy.icon} />}>
        <If when={icon()}>{(name) => <Icon name={name()} size={14} tone={looks[props.state].icon} />}</If>
      </If>
    </If>
  );
}

function Chip(props: { chip: NoticeChip }) {
  const failure: FailureSlot = failureSlot();
  const state = (): ChipState => failure.text() ? "failed" : props.chip.state;
  const look = () => looks[state()];
  const tip = () => failure.text() ?? props.chip.tip;
  const shell = (padding: string) => classes("pointer-events-auto h-7 min-w-0 max-w-full shrink rounded-full border", padding, look().frame);
  const frame = () => classes(shell("pl-2 pr-3"), "justify-center");
  const tooltip = () => {
    const text = tip();
    return text ? <Tip label={text} placement="top" /> : undefined;
  };
  const label = () => [props.chip.label, props.chip.note].filter(Boolean).join(" ");
  const content = () => (
    <Swap value={`${state()}\n${props.chip.label}`} class="min-w-0 flex-row items-center gap-1.5">
      <Lead chip={props.chip} state={state()} />
      <Txt tone={look().text} weight={state() === "reply" ? "medium" : "normal"} lines={1} shrink>{props.chip.label}</Txt>
      <If when={props.chip.note}>
        {(note) => (
          <View class="min-w-0 shrink" classList={{ "opacity-65": state() === "reply" }}>
            <Txt tone={state() === "reply" ? "on-ink" : "3"} lines={1} shrink tabular>{note()}</Txt>
          </View>
        )}
      </If>
    </Swap>
  );
  const body = (area: string) => (
    <If when={props.chip.onPress} else={
      <View testID={props.chip.testID} accessibilityLabel={label()} tooltip={tooltip()} class={area}>{content()}</View>
    }>
      {(press) => (
        <BaseButton
          testID={props.chip.testID}
          accessibilityLabel={label()}
          accessibilityDescription={tip()}
          tooltip={tooltip()}
          disabled={props.chip.disabled}
          hitSlop={isNarrow() ? 8 : 0}
          onPress={() => pressing(failure, press())}
          class={classes("group disabled:opacity-40", !props.chip.disabled && "cursor-pointer", focusRing, area, look().press)}
        >
          {content()}
        </BaseButton>
      )}
    </If>
  );
  return (
    <If when={props.chip.dismiss} else={body(frame())}>
      {(dismiss) => (
        <View class={classes(shell("pr-0.5"), "flex-row items-center gap-0.5")}>
          {body("h-full min-w-0 shrink justify-center rounded-full pl-2 pr-1")}
          <IconButton icon="close" size={20} iconSize={14} label={dismiss().label} onPress={dismiss().onPress}
            testID={props.chip.testID ? `${props.chip.testID}-dismiss` : undefined} />
        </View>
      )}
    </If>
  );
}

export function NoticeChips(props: { chips: NoticeChip[]; identity?: unknown; testID?: string }): JSX.Element {
  return (
    <Presence when={props.chips.length ? props.chips : undefined} identity={props.identity} class="w-full">
      {(chips) => (
        <View testID={props.testID} class="w-full flex-row flex-wrap items-center gap-1.5 pb-2">
          <Each of={chips()} key={(chip) => chip.id}>{(chip) => <Chip chip={chip()} />}</Each>
        </View>
      )}
    </Presence>
  );
}
