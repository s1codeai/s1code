import { context, signal, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { Spinner, Swap, turn } from "../../ui/motion";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Menu } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { focusRing } from "../../ui/styles";
import { Txt } from "../../ui/Txt";

function RowChevron(props: { open?: boolean; look: { size: 12 | 14; tone: "2" | "3" | "4" | "on-ink"; zone: string } }) {
  return (
    <View class={`shrink-0 items-center justify-center ${props.look.zone}`}>
      <View class={turn} classList={{ "rotate-180": props.open === true }}>
        <Icon name="chevron-down" size={props.look.size} tone={props.look.tone} />
      </View>
    </View>
  );
}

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
  detail?: JSX.Element;
  onPress: () => void;
  onMenuOpen?: () => void;
  children: JSX.Element;
};

export type SplitLayout = "button" | "row" | "next" | "soft" | "solid";

const hoverFill = "hover:bg-surface-2 aria-expanded:bg-surface-2";

const splitShapes = {
  button: { frame: "h-7 max-w-full shrink rounded-(--radius-row) border border-line-2 bg-raised", primary: "buttonPrimary", arrow: "buttonArrow",
    content: "h-[26px] min-w-0 flex-row items-center gap-1.5 pl-2.5 pr-2", icon: 14, iconTone: "3", trigger: `rounded-r-(--radius-row) ${hoverFill}`, divider: "",
    chevron: { size: 12, tone: "3", zone: "h-[26px] w-7" }, label: "2", weight: undefined },
  row: { frame: "h-[30px] w-full rounded-(--radius-row)", primary: "rowPrimary", arrow: "rowArrow",
    content: "h-[30px] min-w-0 flex-row items-center gap-[9px] px-2", icon: 16, iconTone: "3", trigger: `h-[30px] justify-center rounded-r-(--radius-row) ${hoverFill}`,
    divider: "opacity-0 group-hover:opacity-100", chevron: { size: 14, tone: "4", zone: "h-[30px] w-[30px]" }, label: "1", weight: undefined },
  next: { frame: "h-[30px] w-full overflow-hidden rounded-(--radius-row) bg-surface-2", primary: "nextPrimary", arrow: "nextArrow",
    content: "h-[30px] min-w-0 flex-row items-center gap-[9px] px-2", icon: 16, iconTone: "1",
    trigger: "h-[30px] justify-center hover:bg-surface-3 aria-expanded:bg-surface-3",
    divider: "", chevron: { size: 14, tone: "2", zone: "h-[30px] w-[30px]" }, label: "1", weight: "medium" },
  soft: { frame: "h-7 w-full overflow-hidden rounded-(--radius-row) bg-surface-3", primary: "softPrimary", arrow: "softArrow",
    content: "h-7 min-w-0 flex-row items-center justify-center gap-1.5 px-2.5", icon: 14, iconTone: "2",
    trigger: "h-7 justify-center hover:bg-surface-4 aria-expanded:bg-surface-4",
    divider: "", chevron: { size: 14, tone: "2", zone: "h-7 w-7" }, label: "1", weight: "medium" },
  solid: { frame: "h-7 w-full overflow-hidden rounded-(--radius-row) bg-ink", primary: "solidPrimary", arrow: "solidArrow",
    content: "h-7 min-w-0 flex-row items-center justify-center gap-1.5 px-2.5", icon: 14, iconTone: "on-ink",
    trigger: "h-7 justify-center hover:opacity-90 aria-expanded:opacity-90",
    divider: "bg-on-ink/20", chevron: { size: 14, tone: "on-ink", zone: "h-7 w-7" }, label: "on-ink", weight: "medium" },
} as const;

const wide = new Set<SplitLayout>(["soft", "solid"]);

const fill = (open: boolean) => open ? "bg-surface-2" : "hover:bg-surface-2";

export function SplitRow(props: SplitRowProps) {
  const open = signal(false);
  const look = () => splitShapes[props.layout ?? "button"];
  const row = () => props.layout === "row";
  const bare = () => props.layout !== undefined && wide.has(props.layout) && !props.busy && !props.success && !props.failed;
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
  return (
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
                <Spinner tone={props.layout === "solid" ? "on-ink" : "3"} />
              </If>
            </Swap>
          </If>
          <If when={props.label}>
            <Swap value={props.label} class="min-w-0 shrink">
              <Txt tone={look().label} weight={look().weight} hoverTone={props.layout === "solid" ? undefined : "1"} lines={1} shrink>{props.label}</Txt>
            </Swap>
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
      <If when={!props.menuHidden}>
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
      </If>
    </View>
  );
}

export type AttentionBadge = { waiting: number; failed: boolean; running: boolean };
export type AttentionNote = { text: string; tone: "warning" | "destructive" | "3" };

export function attentionNote(badge: AttentionBadge, fallback?: string): AttentionNote | undefined {
  if (badge.waiting) return { text: tn("tools.waiting", badge.waiting), tone: "warning" };
  if (badge.failed) return { text: t("tools.failed"), tone: "destructive" };
  if (badge.running) return { text: t("tools.running"), tone: "3" };
  return fallback === undefined ? undefined : { text: fallback, tone: "3" };
}

export type SummaryPlace = "card" | "inline";
export const SummaryPlacement = context<SummaryPlace>("card");

export function SummaryBody(props: { testID?: string; ref?: (view: ViewRef) => void; children: JSX.Element }) {
  return (
    <View ref={props.ref} testID={props.testID} class="min-w-0 overflow-hidden" classList={{ "px-1 pb-1": SummaryPlacement() === "card", "pb-0.5": SummaryPlacement() === "inline" }}>
      {props.children}
    </View>
  );
}

export function SummaryIcon(props: { children?: JSX.Element }) {
  return <View class="w-4 shrink-0 items-center">{props.children}</View>;
}

export function SummaryItem(props: { label: string; testID?: string; disabled?: boolean; onPress: () => void; children: JSX.Element }) {
  return (
    <Pressable shape="row" label={props.label} testID={props.testID} disabled={props.disabled} onPress={props.onPress}>
      <View class="h-7 min-w-0 flex-row items-center gap-[9px] px-2">{props.children}</View>
    </Pressable>
  );
}

export function SummaryLine(props: { children: JSX.Element; testID?: string }) {
  return <View testID={props.testID} class="h-7 min-w-0 flex-row items-center gap-[9px] px-2">{props.children}</View>;
}

export function SummaryDivider() {
  return <View class="mx-2 my-1 h-px bg-line-1" />;
}
