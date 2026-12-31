import { computed, signal, untracked, View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { watch } from "../lib/reactive";
import { Elapsed } from "./Elapsed";
import { failureSlot, pressing, type FailureSlot } from "./failure";
import { Icon } from "./Icon";
import { control, corner } from "./control";
import { MicroButton } from "./IconButton";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { createFoldList, FoldShape, FoldSlot, FoldSwap, FoldText, foldMs, motionEnabled, Spinner, Swap } from "./motion";
import { Popover, popoverMargin } from "./Popover";
import { classes, focusRing, pressScale, type Tone } from "./styles";
import { Tip } from "./Tip";
import { breath, Txt } from "./Txt";

export const DONE_MS = 1_400;
export const chipGap = 6;
const MOVED_CHIP_PRESS_DELAY_MS = 500;
const DISMISS_WIDTH = 23;
const BORDERS = 2;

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

function ChipWords(props: { state: ChipState; text: string; tabular?: boolean }) {
  return <Txt tone={looks[props.state].text} weight={props.state === "reply" ? "medium" : "normal"} lines={1} shrink tabular={props.tabular}>{props.text}</Txt>;
}

function ChipText(props: { chip: NoticeChip; state: ChipState; tight?: boolean; elapsedID?: string; identity?: unknown }) {
  const reply = () => props.state === "reply";
  const count = () => props.chip.short && props.chip.label.startsWith(props.chip.short) ? props.chip.short : undefined;
  const rest = () => props.tight ? "" : props.chip.label.slice(count()?.length ?? 0);
  return (
    <FoldSwap value={count() === undefined ? props.chip.label : "count"} identity={props.identity} class="min-w-0 shrink flex-row items-center gap-1.5">
      <If when={count()} else={<ChipWords state={props.state} text={props.tight && props.chip.short ? props.chip.short : props.chip.label} />}>
        {(value) => (
          <View class="min-w-0 shrink flex-row">
            <FoldSwap value={value()} identity={props.identity} class="shrink-0"><ChipWords state={props.state} text={value()} tabular /></FoldSwap>
            <If when={rest()}>{(words) => <ChipWords state={props.state} text={words()} />}</If>
          </View>
        )}
      </If>
      <If when={props.chip.note}>
        {(note) => (
          <View class="min-w-0 shrink" classList={{ "opacity-65": reply() }}>
            <Txt tone={reply() ? "on-ink" : "3"} lines={1} shrink tabular>{note()}</Txt>
          </View>
        )}
      </If>
      <If when={props.tight ? undefined : props.chip.since}>{(since) => <Elapsed since={since()} testID={props.elapsedID} />}</If>
    </FoldSwap>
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

function Chip(props: { chip: NoticeChip; identity?: unknown; tight: boolean; moved: () => boolean }) {
  const failure: FailureSlot = failureSlot();
  const shape = FoldShape();
  let dropped = false;
  const state = (): ChipState => failure.text() ? "failed" : props.chip.state;
  const look = () => looks[state()];
  const tip = () => failure.text() ?? props.chip.tip;
  const shell = () => classes("overflow-hidden border", control[28].height, corner.round, shape.closed() ? "w-7 shrink-0" : `min-w-0 shrink ${widest}`, look().frame);
  const held = () => shape.closed() ? shape.width() - chipGap - BORDERS - (props.chip.dismiss ? DISMISS_WIDTH : 0) : undefined;
  const press = (run: () => void) => {
    if (!dropped) pressing(failure, run);
    dropped = false;
  };
  const tooltip = () => {
    const text = tip();
    return text ? <Tip label={text} placement="top" /> : undefined;
  };
  const label = () => [props.chip.label, props.chip.note].filter(Boolean).join(" ");
  const content = () => (
    <View class="h-full min-w-0 justify-center rounded-full pl-1.5" style={{ width: held() }} classList={{ "group-hover:bg-surface-2": look().wash === true, "pr-1": props.chip.dismiss !== undefined, "pr-3": props.chip.dismiss === undefined }}>
      <View class="min-w-0 flex-row items-center gap-1.5">
        <Swap value={state()} identity={props.identity} class="shrink-0"><Lead chip={props.chip} state={state()} /></Swap>
        <FoldText class="min-w-0 shrink">
          <ChipText chip={props.chip} state={state()} tight={props.tight} elapsedID="background-elapsed" identity={props.identity} />
        </FoldText>
      </View>
    </View>
  );
  const pressable = (area: () => string) => (
    <If when={props.chip.onPress} else={
      <View testID={props.chip.testID} accessibilityLabel={label()} tooltip={tooltip()} class={area()}>{content()}</View>
    }>
      {(run) => (
        <BaseButton
          testID={props.chip.testID}
          accessibilityLabel={label()}
          accessibilityDescription={tip()}
          tooltip={tooltip()}
          disabled={props.chip.disabled}
          hitSlop={isNarrow() ? 8 : 0}
          onPressDown={() => { dropped = props.moved(); }}
          onPress={() => press(run())}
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
        <View class={classes(shell(), "flex-row items-center gap-0.5 pr-[3px]")}>
          {body(() => "h-full min-w-0 shrink rounded-full")}
          <MicroButton icon="close" round label={dismiss().label} onPress={dismiss().onPress}
            testID={props.chip.testID ? `${props.chip.testID}-dismiss` : undefined} />
        </View>
      )}
    </If>
  );
}

type ChipPlace = Pick<NoticeChip, "id" | "label">;

const placeOf = (list: ChipPlace[], index: number) => JSON.stringify(list.slice(0, index).map(({ id, label }) => [id, label]));

export function displacedChips(before: ChipPlace[], after: ChipPlace[]): string[] {
  const places = new Map(before.map(({ id }, index) => [id, placeOf(before, index)]));
  return after
    .filter(({ id }, index) => places.has(id) ? places.get(id) !== placeOf(after, index) : after.slice(index + 1).some((next) => places.has(next.id)))
    .map(({ id }) => id);
}

function shiftGuard(chips: () => NoticeChip[], identity: () => unknown) {
  const movedAt = new Map<string, number>();
  let owner = untracked(identity);
  let places = untracked(chips);
  watch(chips, (next) => {
    const current = identity();
    if (owner !== current) movedAt.clear();
    else for (const id of displacedChips(places, next)) movedAt.set(id, Date.now());
    owner = current;
    places = next;
  });
  return (id: string) => Date.now() - (movedAt.get(id) ?? -Infinity) < MOVED_CHIP_PRESS_DELAY_MS;
}

function slotFit(chip: NoticeChip, tight: boolean): string {
  if (!tight || (chip.state === "reply" && !chip.short)) return "min-w-0 shrink";
  return chip.short ? "shrink-0" : "min-w-[62px] shrink-[100]";
}

export function NoticeChips(props: { chips: NoticeChip[]; identity?: unknown; testID?: string; room?: number; onWidth?: (width: number) => void }): JSX.Element {
  const natural = signal(0);
  const tight = () => props.room !== undefined && natural() > props.room;
  const entries = createFoldList(() => props.chips, () => props.identity);
  const moved = shiftGuard(() => props.chips, () => props.identity);
  const flow = computed(() => JSON.stringify(entries().map(({ value, leaving }) => [value.id, leaving, value.label, value.note])));
  let changedAt = 0;
  watch(flow, () => { changedAt = Date.now(); });
  return (
    <If when={entries().length > 0}>
      <View class="relative w-full flex-row pb-2">
        <If when={props.room !== undefined}><ChipGauge chips={props.chips} onWidth={(width) => natural.set(width)} /></If>
        <View testID={props.testID} class="min-w-0 shrink flex-row items-center" onLayout={({ bounds }) => props.onWidth?.(bounds.size.width - chipGap)}>
          <Each of={entries()} key={({ value }) => value.id}>
            {(entry) => (
              <FoldSlot arriving={entry().arriving} leaving={entry().leaving} flow={`${flow()}${tight()}`} identity={props.identity}
                settled={() => Date.now() - changedAt > foldMs} class={slotFit(entry().value, tight())}>
                <View class="min-w-0 shrink flex-row pr-1.5">
                  <Chip chip={entry().value} identity={props.identity} tight={tight()} moved={() => moved(entry().value.id)} />
                </View>
              </FoldSlot>
            )}
          </Each>
        </View>
      </View>
    </If>
  );
}
