import { context, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { Pressable } from "../../ui/Pressable";
import { cardInset } from "../../ui/styles";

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
    <View ref={props.ref} testID={props.testID} class="min-w-0 overflow-hidden" classList={{ [cardInset.body]: SummaryPlacement() === "card", "pb-0.5": SummaryPlacement() === "inline" }}>
      {props.children}
    </View>
  );
}

export function SummaryIcon(props: { children?: JSX.Element }) {
  return <View class="min-w-4 shrink-0 items-center">{props.children}</View>;
}

export function SummaryItem(props: { label: string; testID?: string; disabled?: boolean; onPress: () => void; children: JSX.Element }) {
  return (
    <Pressable shape="row" label={props.label} testID={props.testID} disabled={props.disabled} onPress={props.onPress}>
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
