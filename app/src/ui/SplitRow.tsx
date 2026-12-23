import { computed, signal, View, type JSX } from "nsh";
import { Button } from "./Button";
import { control, corner } from "./control";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { Menu } from "./Menu";
import { FoldEdge, FoldSwap, Spinner, Swap, turn } from "./motion";
import { Pressable } from "./Pressable";
import { focusRing } from "./styles";
import { Tip } from "./Tip";
import { Txt } from "./Txt";

function RowChevron(props: { open?: boolean; look: { size: 14 | 16; tone: "2" | "3" | "4" | "on-ink"; zone: string } }) {
  return (
    <View class={`shrink-0 items-center justify-center ${props.look.zone}`}>
      <View class={turn} classList={{ "rotate-180": props.open === true }}>
        <Icon name="chevron-down" size={props.look.size} tone={props.look.tone} />
      </View>
    </View>
  );
}

export type SplitCancel = { label: string; testID: string; disabled?: boolean; onPress: () => void };

export type SplitRowProps = {
  icon: IconName;
  label: string;
  labels?: readonly string[];
  compact?: boolean;
  layout?: SplitLayout;
  accessibilityLabel?: string;
  tooltip?: string;
  disabled?: boolean;
  testID?: string;
  menuLabel: string;
  menuTooltip?: string;
  menuDisabled?: boolean;
  menuHidden?: boolean;
  triggerTestID?: string;
  busy?: boolean;
  success?: boolean;
  failed?: boolean;
  steady?: boolean;
  identity?: unknown;
  cancel?: SplitCancel;
  detail?: JSX.Element;
  onPress: () => void;
  onMenuOpen?: () => void;
  children: JSX.Element;
};

export type SplitLayout = "button" | "row" | "next" | "soft" | "solid";

const hoverFill = "hover:bg-surface-2 aria-expanded:bg-surface-2";

const washes = "transition-colors duration-180 ease-out";

const splitShapes = {
  button: { frame: `relative max-w-full shrink bg-raised ${control[24].height} ${control[24].corner}`, primary: "buttonPrimary", arrow: "buttonArrow",
    content: "h-6 min-w-0 flex-row items-center gap-1.5 pl-1.5 pr-2", icon: 14, iconTone: "3", trigger: `${corner.compactEnd} ${hoverFill}`, divider: "",
    chevron: { size: 14, tone: "3", zone: "size-6" }, text: "small", label: "2", weight: undefined },
  row: { frame: `w-full ${control[28].height} ${corner.row}`, primary: "rowPrimary", arrow: "rowArrow",
    content: "h-7 min-w-0 flex-row items-center gap-2 px-2", icon: 16, iconTone: "3", trigger: `h-7 justify-center ${corner.rowEnd} ${hoverFill}`,
    divider: "opacity-0 group-hover:opacity-100", chevron: { size: 16, tone: "4", zone: "size-7" }, text: "ui", label: "1", weight: undefined },
  next: { frame: `w-full overflow-hidden bg-surface-2 ${control[28].height} ${corner.row}`, primary: "nextPrimary", arrow: "nextArrow",
    content: "h-7 min-w-0 flex-row items-center gap-2 px-2", icon: 16, iconTone: "1",
    trigger: "h-7 justify-center hover:bg-surface-3 aria-expanded:bg-surface-3",
    divider: "", chevron: { size: 16, tone: "2", zone: "size-7" }, text: "ui", label: "1", weight: "medium" },
  soft: { frame: `w-full overflow-hidden bg-surface-3 ${washes} ${control[28].height} ${corner.row}`, primary: "softPrimary", arrow: "softArrow",
    content: "h-7 min-w-0 flex-row items-center justify-center gap-1.5 px-2.5", icon: 16, iconTone: "2",
    trigger: "h-7 justify-center hover:bg-surface-4 aria-expanded:bg-surface-4",
    divider: "", chevron: { size: 16, tone: "2", zone: "size-7" }, text: "ui", label: "1", weight: "medium" },
  solid: { frame: `w-full overflow-hidden bg-ink ${washes} ${control[28].height} ${corner.row}`, primary: "solidPrimary", arrow: "solidArrow",
    content: "h-7 min-w-0 flex-row items-center justify-center gap-1.5 px-2.5", icon: 16, iconTone: "on-ink",
    trigger: "h-7 justify-center hover:opacity-90 aria-expanded:opacity-90",
    divider: "bg-on-ink/20", chevron: { size: 16, tone: "on-ink", zone: "size-7" }, text: "ui", label: "on-ink", weight: "medium" },
} as const;

const wide = new Set<SplitLayout>(["soft", "solid"]);
const block = new Set<SplitLayout>(["next", "soft", "solid"]);

const fill = (open: boolean) => open ? "bg-surface-2" : "hover:bg-surface-2";

export function SplitRow(props: SplitRowProps) {
  const open = signal(false);
  const look = () => splitShapes[props.layout ?? "button"];
  const row = () => props.layout === "row";
  const framed = () => (props.layout ?? "button") === "button";
  const bare = () => props.layout !== undefined && wide.has(props.layout) && !props.busy && !props.success && !props.failed;
  const blocks = () => props.layout !== undefined && block.has(props.layout);
  const lifts = () => props.failed || props.layout === "solid" ? undefined : "1";
  const changeOpen = (next: boolean) => {
    open.set(next);
    if (next) props.onMenuOpen?.();
  };
  const menuTip = () => props.menuTooltip && !open() ? <Tip label={props.menuTooltip} /> : undefined;
  const state = () => {
    if (props.busy) return "busy";
    if (props.failed) return "failed";
    return props.success ? "success" : props.icon;
  };
  const iconTone = () => {
    if (props.failed) return "destructive";
    return props.success ? "success" : look().iconTone;
  };
  const cancel = computed<SplitCancel | undefined>((held) => props.cancel ?? held);
  const words = () => (
    <Txt size={look().text} tone={look().label} weight={look().weight} hoverTone={props.layout === "solid" ? undefined : "1"} lines={1} shrink>{props.label}</Txt>
  );
  const arrow = () => (
    <>
      <View class={`h-4 w-px shrink-0 ${props.layout === "solid" ? "" : "bg-line-1"} ${row() && open() ? "" : look().divider}`} />
      <If when={props.menuDisabled && !open()} else={
        <Menu label={props.menuLabel} align="end" onOpenChange={changeOpen}
          trigger={
            <View testID={props.triggerTestID} accessibilityLabel={props.menuLabel} tooltip={menuTip()}
              class={`shrink-0 ${look().trigger} ${focusRing}`}>
              <RowChevron open={open()} look={look().chevron} />
            </View>
          }>
          {props.children}
        </Menu>
      }>
        <Pressable shape={look().arrow} label={props.menuLabel} disabled keepDisabledOpacity={props.steady}
          testID={props.triggerTestID} tooltip={menuTip()} onPress={() => {}}>
          <RowChevron look={look().chevron} />
        </Pressable>
      </If>
    </>
  );
  const frame = () => (
    <View class={`group flex-row items-center ${look().frame} ${row() ? fill(open()) : ""}`}>
      <If when={props.labels} else={
      <Pressable
        shape={look().primary}
        keepDisabledOpacity={props.busy || props.success || props.steady}
        label={props.accessibilityLabel ?? props.label}
        testID={props.testID}
        disabled={props.disabled}
        tooltip={props.tooltip && props.tooltip !== props.label ? <Tip label={props.tooltip} /> : undefined}
        onPress={() => { if (!props.disabled) props.onPress(); }}
      >
        <View class={look().content}>
          <If when={!bare()}>
            <Swap value={state()}>
              <If when={props.busy} else={<Icon name={props.failed ? "alert-circle" : props.icon} size={look().icon} tone={iconTone()} hoverTone={lifts()} />}>
                <Spinner size={look().icon} tone={props.layout === "solid" ? "on-ink" : "3"} />
              </If>
            </Swap>
          </If>
          <If when={props.label}>
            <If when={blocks()} else={<Swap value={props.label} class="min-w-0 shrink">{words()}</Swap>}>
              <FoldSwap value={props.label} identity={props.identity} class="min-w-0 shrink">{words()}</FoldSwap>
            </If>
          </If>
          {props.detail}
        </View>
      </Pressable>
      }>
        {(labels) => (
          <Button label={props.compact ? "" : props.label} accessibilityLabel={props.accessibilityLabel ?? props.label}
            labels={props.compact ? [] : labels()} icon={props.icon} busy={props.busy}
            failed={props.failed ? props.tooltip : undefined}
            disabled={props.disabled} size="small" testID={props.testID}
            tooltip={props.tooltip || props.compact ? <Tip label={props.tooltip ?? props.label} /> : undefined} onPress={props.onPress} />
        )}
      </If>
      <If when={blocks()} else={<If when={!props.menuHidden}>{arrow()}</If>}>
        <FoldEdge open={!props.menuHidden}>{arrow()}</FoldEdge>
      </If>
      <If when={framed()}><View class={`pointer-events-none absolute inset-0 border border-line-2 ${corner.compact}`} /></If>
    </View>
  );
  return (
    <If when={blocks()} else={frame()}>
      <View class="w-full flex-row items-center">
        <View class="min-w-0 flex-1">{frame()}</View>
        <FoldEdge open={props.cancel !== undefined} clip class="pl-1.5">
          <If when={cancel()}>
            {(value) => <Button variant="outline" label={value().label} testID={value().testID} disabled={value().disabled} onPress={value().onPress} />}
          </If>
        </FoldEdge>
      </View>
    </If>
  );
}
