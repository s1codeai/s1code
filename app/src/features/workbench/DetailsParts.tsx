import { context, signal, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { ease, Swap } from "../../ui/motion";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Menu } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { focusRing } from "../../ui/styles";
import { Txt } from "../../ui/Txt";

function RowChevron(props: { open?: boolean }) {
  return (
    <View class="h-[26px] w-7 shrink-0 items-center justify-center">
      <View class={`transition-transform ${ease.snap}`} classList={{ "rotate-180": props.open === true }}>
        <Icon name="chevron-down" size={12} tone="3" />
      </View>
    </View>
  );
}

export function SplitRow(props: {
  icon: IconName;
  label: string;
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
  steady?: boolean;
  detail?: JSX.Element;
  onPress: () => void;
  onMenuOpen?: () => void;
  children: JSX.Element;
}) {
  const open = signal(false);
  const changeOpen = (next: boolean) => {
    open.set(next);
    if (next) props.onMenuOpen?.();
  };
  const menuTip = () => props.menuTooltip && !open() ? <Tip label={props.menuTooltip} /> : undefined;
  const state = () => {
    if (props.busy) return "busy";
    return props.success ? "success" : props.icon;
  };
  return (
    <View class="group h-7 max-w-full shrink flex-row items-center rounded-full border border-line-2 bg-raised">
      <Pressable
        shape="pillPrimary"
        keepDisabledOpacity={props.busy || props.success || props.steady}
        label={props.accessibilityLabel ?? props.label}
        testID={props.testID}
        disabled={props.disabled}
        tooltip={props.tooltip && props.tooltip !== props.label ? <Tip label={props.tooltip} /> : undefined}
        onPress={() => { if (!props.disabled) props.onPress(); }}
      >
        <View class="h-[26px] min-w-0 flex-row items-center gap-1.5 pl-2.5 pr-2">
          <Swap value={state()} kind={(next) => next === "success" ? "pop" : "fade"}>
            <If when={props.busy} else={<Icon name={props.icon} size={14} tone={props.success ? "success" : "3"} hoverTone="1" />}>
              <Glyph kind="spin" />
            </If>
          </Swap>
          <If when={props.label}>
            <Swap value={props.label} kind="fade" class="min-w-0 shrink">
              <Txt tone="2" hoverTone="1" lines={1} shrink>{props.label}</Txt>
            </Swap>
          </If>
          {props.detail}
        </View>
      </Pressable>
      <If when={!props.menuHidden}>
        <View class="h-4 w-px shrink-0 bg-line-1" />
        <If when={props.menuDisabled && !open()} else={
          <Menu label={props.menuLabel} align="end" onOpenChange={changeOpen}
            trigger={
              <View testID={props.triggerTestID} accessibilityLabel={props.menuLabel} tooltip={menuTip()}
                class={`shrink-0 rounded-r-full hover:bg-surface-2 active:bg-surface-3 aria-expanded:bg-surface-2 ${focusRing} ring-inset ring-offset-1`}>
                <RowChevron open={open()} />
              </View>
            }>
            {props.children}
          </Menu>
        }>
          <Pressable shape="pillArrow" label={props.menuLabel} disabled keepDisabledOpacity={props.steady}
            testID={props.triggerTestID} tooltip={menuTip()} onPress={() => {}}>
            <RowChevron />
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
    <View ref={props.ref} testID={props.testID} class="min-w-0" classList={{ "px-1 pb-1": SummaryPlacement() === "card", "pb-0.5": SummaryPlacement() === "inline" }}>
      {props.children}
    </View>
  );
}

export function SummaryFooter(props: { children: JSX.Element }) {
  const card = () => SummaryPlacement() === "card";
  return (
    <View class="min-w-0 flex-row items-center gap-2 pr-1.5"
      classList={{ "h-[38px] border-t border-line-1 pl-3": card(), "h-[34px] pl-2.5": !card() }}>
      {props.children}
    </View>
  );
}

export function SummaryItem(props: { label: string; testID?: string; onPress: () => void; children: JSX.Element }) {
  return (
    <Pressable shape="row" label={props.label} testID={props.testID} onPress={props.onPress}>
      <View class="h-7 min-w-0 flex-row items-center gap-2 px-2">{props.children}</View>
    </Pressable>
  );
}

export function SummaryLine(props: { children: JSX.Element; testID?: string }) {
  return <View testID={props.testID} class="h-7 min-w-0 flex-row items-center gap-2 px-2">{props.children}</View>;
}

export function SummaryDivider() {
  return <View class="mx-2 my-1 h-px bg-line-1" />;
}
