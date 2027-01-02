import { Image, signal, View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { isAvailable } from "nsh/desktop";
import type { WorkstreamColor, WorkstreamLookView } from "../store/types";
import { control, corner } from "./control";
import { pickIcons, type PickIconName } from "./pickIcons";
import { classes, focusRing, iconSize, pressScale, tintTone } from "./styles";
import { Tip } from "./Tip";

const tints: Record<WorkstreamColor, string> = {
  red: "tint-project-red",
  orange: "tint-project-orange",
  yellow: "tint-project-yellow",
  green: "tint-project-green",
  cyan: "tint-project-cyan",
  blue: "tint-project-blue",
  purple: "tint-project-purple",
  pink: "tint-project-pink",
};

const swatches: Record<WorkstreamColor, string> = {
  red: "bg-project-red",
  orange: "bg-project-orange",
  yellow: "bg-project-yellow",
  green: "bg-project-green",
  cyan: "bg-project-cyan",
  blue: "bg-project-blue",
  purple: "bg-project-purple",
  pink: "bg-project-pink",
};

export const defaultPick: PickIconName = "layers";

export const isPick = (name: string): name is PickIconName => name in pickIcons;

export const pickOf = (icon: string | null | undefined): PickIconName => icon && isPick(icon) ? icon : defaultPick;

export const plainLook: WorkstreamLookView = { icon: null, color: null };

export const lookWith = (icon: PickIconName | null, color: WorkstreamColor): WorkstreamLookView => ({ icon, color });

export const paintLook = (look: WorkstreamLookView, color: WorkstreamColor | null): WorkstreamLookView => ({ ...look, color });

export function PickIcon(props: { look: WorkstreamLookView; size?: 14 | 16 | 18; tone?: "1" | "2" | "3"; testID?: string }) {
  return (
    <Image
      testID={props.testID}
      src={pickIcons[pickOf(props.look.icon)].src}
      class={classes("shrink-0", iconSize[props.size ?? 16], props.look.color ? tints[props.look.color] : tintTone[props.tone ?? "2"])}
    />
  );
}

const badges: Record<24 | 28 | 32, string> = { 24: "size-6", 28: "size-7", 32: "size-8" };

export function PickBadge(props: { look: WorkstreamLookView; size: 24 | 28 | 32; covered?: boolean; children?: JSX.Element }) {
  const placed = signal(!isAvailable);
  return (
    <View class={`shrink-0 items-center justify-center ${corner.round} ${badges[props.size]} ${props.look.color ? swatches[props.look.color] : "bg-ink"}`} onLayout={() => placed.set(true)}>
      <Image src={placed() ? pickIcons[pickOf(props.look.icon)].src : undefined} class={classes("shrink-0", iconSize[props.size === 32 ? 16 : 14], tintTone["on-ink"])} classList={{ "opacity-0": props.covered === true }} />
      {props.children}
    </View>
  );
}

export const lookColumns = 8;
export const lookPanel = "gap-1.5 p-[7px]";
export const lookScroll = "h-64";

function Cell(props: { label: string; selected: boolean; testID: string; class: string; onPress: () => void; children: JSX.Element }) {
  return (
    <BaseButton role="radio" selected={props.selected} accessibilityLabel={props.label} testID={props.testID} tooltip={<Tip label={props.label} placement="top" />}
      class={`items-center justify-center ${corner.compact} hover:bg-surface-2 selected:bg-surface-3 ${focusRing} ${props.class}`} onPress={props.onPress}>
      {props.children}
    </BaseButton>
  );
}

export function PickCell(props: { look: WorkstreamLookView; selected: boolean; label: string; testID: string; onPress: () => void }) {
  return <Cell {...props} class="h-8 w-[12.5%]"><PickIcon look={props.look} /></Cell>;
}

export function ColorCell(props: { color: WorkstreamColor | null; selected: boolean; label: string; testID: string; onPress: () => void }) {
  return (
    <Cell {...props} class="h-7 flex-1">
      <If when={props.color} else={
        <View class="size-3.5 items-center justify-center rounded-full border border-fg-4"><View class="h-px w-2.5 -rotate-45 bg-fg-4" /></View>
      }>
        {(color) => <View class={`size-3.5 rounded-full ${swatches[color()]}`} />}
      </If>
    </Cell>
  );
}

export function LookTrigger(props: { look: WorkstreamLookView; label: string; open: boolean; framed?: boolean; testID: string }) {
  return (
    <View testID={props.testID} accessibilityLabel={props.label} tooltip={props.open ? undefined : <Tip label={props.label} />}
      class={`shrink-0 items-center justify-center hover:bg-surface-3 aria-expanded:bg-surface-3 ${focusRing} ${pressScale}`}
      classList={{ [`${control[28].square} ${control[28].corner} bg-surface-2`]: props.framed === true, [`${control[24].square} ${control[24].corner}`]: props.framed !== true }}>
      <PickIcon look={props.look} />
    </View>
  );
}
