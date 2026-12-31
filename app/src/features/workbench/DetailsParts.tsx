import { context, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { Pressable } from "../../ui/Pressable";
import { isNarrow } from "../../ui/layout";
import { cardInset } from "../../ui/styles";
import { Txt } from "../../ui/Txt";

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

const inline = () => SummaryPlacement() === "inline";
const line = () => inline() ? "group h-6 min-w-0 flex-row items-center gap-2 pl-8 pr-2" : "h-7 min-w-0 flex-row items-center gap-2 px-2";

export function SummaryBody(props: { testID?: string; ref?: (view: ViewRef) => void; children: JSX.Element }) {
  return (
    <View ref={props.ref} testID={props.testID} class="min-w-0 overflow-hidden" classList={{ [cardInset.body]: SummaryPlacement() === "card", "pb-1": inline() }}>
      {props.children}
    </View>
  );
}

export function SummaryIcon(props: { children?: JSX.Element }) {
  return <If when={!inline()}><View class="min-w-4 shrink-0 items-center">{props.children}</View></If>;
}

export function SummaryLabel(props: { children: JSX.Element }) {
  return <Txt size={inline() ? "small" : "ui"} tone={inline() ? "2" : "1"} grow lines={1}>{props.children}</Txt>;
}

export function SummaryItem(props: { label: string; testID?: string; disabled?: boolean; onPress: () => void; children: JSX.Element }) {
  return (
    <Pressable shape="row" label={props.label} testID={props.testID} disabled={props.disabled} onPress={props.onPress}>
      <View class={line()}>{props.children}</View>
    </Pressable>
  );
}

export function SummaryLine(props: { children: JSX.Element; testID?: string; label?: string; tooltip?: JSX.Element }) {
  return <View testID={props.testID} class={line()} accessibilityLabel={props.label} tooltip={props.tooltip}>{props.children}</View>;
}

export function SummaryAction(props: { children: JSX.Element }) {
  const quiet = () => inline() && !isNarrow();
  return <View class="shrink-0" classList={{ "opacity-0 group-hover:opacity-100 group-focus-within:opacity-100": quiet() }}>{props.children}</View>;
}

export function SummaryDivider() {
  return <If when={!inline()}><View class="mx-2 my-1 h-px bg-line-1" /></If>;
}
