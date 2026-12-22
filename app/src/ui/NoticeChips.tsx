import { signal, View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Elapsed } from "./Elapsed";
import { failureSlot, pressing, type FailureSlot } from "./failure";
import { Icon } from "./Icon";
import { IconButton } from "./IconButton";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { motionEnabled, Presence, Spinner, Swap } from "./motion";
import { Popover, popoverMargin } from "./Popover";
import { classes, focusRing, pressScale, type Tone } from "./styles";
import { Tip } from "./Tip";
import { breath, Txt } from "./Txt";

export const DONE_MS = 1_400;

export type ChipState = "reply" | "action" | "warning" | "busy" | "failed" | "done";

export type NoticeChip = {
  id: string;
  state: ChipState;
  icon?: IconName;
  label: string;
  short?: string;
  note?: string;
  since?: number;
  tip?: string;
  testID?: string;
  disabled?: boolean;
  onPress?: () => void;
  dismiss?: { label: string; onPress: () => void };
  panel?: { label: string; open: boolean; onOpenChange: (open: boolean) => void; content: () => JSX.Element };
};

type ChipLook = { frame: string; press?: string; wash?: boolean; text: Tone; icon: Tone };

const looks: Record<ChipState, ChipLook> = {
  reply: { frame: "border-transparent bg-ink", press: "hover:opacity-85", text: "on-ink", icon: "on-ink" },
  action: { frame: "border-line-2 bg-background", wash: true, text: "2", icon: "3" },
  warning: { frame: "border-warning/35 bg-background", wash: true, text: "warning", icon: "warning" },
  busy: { frame: "border-line-2 bg-background", wash: true, text: "3", icon: "3" },
  failed: { frame: "border-destructive/35 bg-background", wash: true, text: "destructive", icon: "destructive" },
  done: { frame: "border-line-2 bg-background", text: "2", icon: "success" },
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

const widest = "max-w-[260px]";

function ChipText(props: { chip: NoticeChip; state: ChipState; tight?: boolean; elapsedID?: string }) {
  const reply = () => props.state === "reply";
  const short = () => props.tight ? props.chip.short : undefined;
  return (
    <>
      <Txt tone={looks[props.state].text} weight={reply() ? "medium" : "normal"} lines={1} shrink tabular={short() !== undefined}>{short() ?? props.chip.label}</Txt>
      <If when={props.chip.note}>
        {(note) => (
          <View class="min-w-0 shrink" classList={{ "opacity-65": reply() }}>
            <Txt tone={reply() ? "on-ink" : "3"} lines={1} shrink tabular>{note()}</Txt>
          </View>
        )}
      </If>
      <If when={props.tight ? undefined : props.chip.since}>{(since) => <Elapsed since={since()} testID={props.elapsedID} />}</If>
    </>
  );
}

function ChipGauge(props: { chips: NoticeChip[]; onWidth: (width: number) => void }) {
  return (
    <View accessibilityElementsHidden importantForAccessibility="no-hide-descendants" class="pointer-events-none absolute inset-0 flex-row overflow-hidden opacity-0">
      <View class="shrink-0 flex-row gap-1.5" onLayout={({ bounds }) => props.onWidth(bounds.size.width)}>
        <Each of={props.chips} key={(chip) => chip.id}>
          {(chip) => (
            <View class={`h-7 shrink-0 flex-row items-center gap-1.5 border border-transparent pl-1.5 ${widest}`} classList={{ "pr-7": chip().dismiss !== undefined, "pr-3": chip().dismiss === undefined }}>
              <View class="size-3.5 shrink-0" />
              <ChipText chip={chip()} state={chip().state} />
            </View>
          )}
        </Each>
      </View>
    </View>
  );
}

function Chip(props: { chip: NoticeChip; identity?: unknown; tight: boolean }) {
  const failure: FailureSlot = failureSlot();
  const state = (): ChipState => failure.text() ? "failed" : props.chip.state;
  const look = () => looks[state()];
  const tip = () => failure.text() ?? props.chip.tip;
  const give = () => {
    if (!props.tight) return "min-w-0 shrink";
    if (props.chip.short) return "shrink-0";
    return state() === "reply" ? "min-w-0 shrink" : "min-w-14 shrink-[100]";
  };
  const shell = () => classes("h-7 rounded-full border", widest, give(), look().frame);
  const tooltip = () => {
    const text = tip();
    return text ? <Tip label={text} placement="top" /> : undefined;
  };
  const label = () => [props.chip.label, props.chip.note].filter(Boolean).join(" ");
  const content = () => (
    <View class="h-full min-w-0 justify-center rounded-full pl-1.5" classList={{ "group-hover:bg-surface-2": look().wash === true, "pr-1": props.chip.dismiss !== undefined, "pr-3": props.chip.dismiss === undefined }}>
      <Swap value={`${state()}\n${props.chip.label}`} identity={props.identity} class="min-w-0 flex-row items-center gap-1.5">
        <Lead chip={props.chip} state={state()} />
        <ChipText chip={props.chip} state={state()} tight={props.tight} elapsedID="background-elapsed" />
      </Swap>
    </View>
  );
  const pressable = (area: () => string) => (
    <If when={props.chip.onPress} else={
      <View testID={props.chip.testID} accessibilityLabel={label()} tooltip={tooltip()} class={area()}>{content()}</View>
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
          class={classes("group disabled:opacity-40", focusRing, pressScale, area(), look().press)}
        >
          {content()}
        </BaseButton>
      )}
    </If>
  );
  const body = (area: () => string) => (
    <If when={props.chip.panel} else={pressable(area)}>
      {(panel) => (
        <Popover open={panel().open} placement="top" size="medium" margin={popoverMargin()} onOpenChange={(open) => panel().onOpenChange(open)} trigger={
          <View testID={props.chip.testID} accessibilityLabel={panel().label} accessibilityHint={label()}
            class={classes("group", focusRing, area())}>
            {content()}
          </View>
        }>
          {panel().content()}
        </Popover>
      )}
    </If>
  );
  return (
    <If when={props.chip.dismiss} else={body(shell)}>
      {(dismiss) => (
        <View class={classes(shell(), "flex-row items-center gap-0.5 pr-0.5")}>
          {body(() => "h-full min-w-0 shrink rounded-full")}
          <IconButton icon="close" size={20} iconSize={14} label={dismiss().label} onPress={dismiss().onPress}
            testID={props.chip.testID ? `${props.chip.testID}-dismiss` : undefined} />
        </View>
      )}
    </If>
  );
}

export function NoticeChips(props: { chips: NoticeChip[]; identity?: unknown; testID?: string; room?: number; onWidth?: (width: number) => void }): JSX.Element {
  const natural = signal(0);
  const tight = () => props.room !== undefined && natural() > props.room;
  return (
    <Presence when={props.chips.length ? props.chips : undefined} identity={props.identity} class="w-full">
      {(chips) => (
        <View class="relative w-full flex-row pb-2">
          <If when={props.room !== undefined}><ChipGauge chips={chips()} onWidth={(width) => natural.set(width)} /></If>
          <View testID={props.testID} class="min-w-0 shrink flex-row items-center gap-1.5" onLayout={({ bounds }) => props.onWidth?.(bounds.size.width)}>
            <Each of={chips()} key={(chip) => chip.id}>{(chip) => <Chip chip={chip()} identity={props.identity} tight={tight()} />}</Each>
          </View>
        </View>
      )}
    </Presence>
  );
}
