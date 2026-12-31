import { cleanup, context, signal, View, type JSX, type Signal } from "nsh";
import { watch } from "../lib/reactive";
import { Tooltip as BaseTooltip } from "nsh/base";
import { corner } from "./control";
import { FreshRow } from "./ControlRow";
import { Kbd } from "./Kbd";
import { hoverMargin, hoverWidth, panelWidth, type PanelSize } from "./layout";
import { popupFade, popupStart } from "./motion";
import { Txt, type TxtSize } from "./Txt";
import { hintSurface, type Tone } from "./styles";

export type TipProps = {
  label: string;
  detail?: string;
  suppressed?: boolean;
  shown?: string[];
  clipped?: boolean;
  maxWidth?: number;
  shortcut?: string;
  placement?: "top" | "bottom" | "left" | "right";
  onOpenChange?: (open: boolean) => void;
};

const HOVER_DELAY = 600;

const NestedTip = context<Signal<TipProps | null> | null>(null);

export function outerHoverClaim(): (shown: boolean) => void {
  const nested = NestedTip();
  const claim: TipProps = { label: "" };
  const release = () => {
    if (nested?.() === claim) nested.set(null);
  };
  if (nested) cleanup(release);
  return (shown) => {
    if (shown) nested?.set(claim);
    else release();
  };
}

export function Tip(props: TipProps) {
  const nested = NestedTip();
  const release = () => {
    if (nested?.() === props) nested.set(null);
  };
  if (nested) cleanup(release);
  const detail = () => props.detail !== props.label ? props.detail : undefined;
  const echoes = () => props.shown !== undefined && props.clipped !== true
    && [props.label, detail()].every((text) => text === undefined || props.shown?.includes(text) === true);
  const suppressed = () => props.suppressed === true || echoes();
  return (
    <BaseTooltip
      placement={props.placement ?? "bottom"}
      margin={hoverMargin()}
      onOpenChange={({ open }) => {
        if (open) nested?.set(props);
        else release();
        props.onOpenChange?.(open);
      }}
      offset={6}
      delay={HOVER_DELAY}
      class={`flex-row items-center gap-3 ${corner.row} ${hintSurface} ${popupFade}`}
      style={{ maxWidth: hoverWidth(props.maxWidth) }}
      classList={{
        hidden: suppressed(),
        "pl-[9px] pr-[7px]": props.shortcut !== undefined,
        "px-[9px]": props.shortcut === undefined,
        "py-[5px]": !detail(),
        "py-1.5": !!detail(),
      }}
      startingClass={popupStart()}
    >
      <If when={!suppressed()}>
        <HintText label={props.label} detail={detail()} />
        <If when={props.shortcut}>{(keys) => <Kbd keys={keys()} />}</If>
      </If>
    </BaseTooltip>
  );
}

export type ClipTextProps = {
  text: string;
  probe: boolean;
  size?: TxtSize;
  weight?: "normal" | "medium";
  tone?: Tone;
  hoverTone?: "1" | "2";
  middle?: boolean;
  fill?: boolean;
  onClip: (clipped: boolean) => void;
};

export function ClipText(props: ClipTextProps) {
  const shown = signal(0);
  const full = signal(0);
  watch(() => props.probe && full() > shown() + 0.5, (clipped) => props.onClip(clipped));
  return (
    <View class="relative min-w-0" classList={{ "flex-1": props.fill === true, shrink: props.fill !== true }}
      onLayout={({ bounds }) => shown.set(bounds.size.height)}>
      <Txt size={props.size} weight={props.weight} tone={props.tone} hoverTone={props.hoverTone} middle={props.middle} lines={1}>
        {props.text}
      </Txt>
      <If when={props.probe}>
        <View
          class="pointer-events-none absolute inset-x-0 top-0 opacity-0"
          accessibilityElementsHidden
          importantForAccessibility="no-hide-descendants"
          onLayout={({ bounds }) => full.set(bounds.size.height)}
        >
          <Txt size={props.size} weight={props.weight}>{props.text}</Txt>
        </View>
      </If>
    </View>
  );
}

export function HintText(props: { label: string; detail?: string; small?: boolean }) {
  return (
    <View testID="hint-text" class="min-w-0 shrink gap-0.5">
      <Txt size={props.small ? "small" : "ui"} weight={props.detail ? "medium" : "normal"} lines={props.detail ? 1 : 2}>
        {props.label}
      </Txt>
      <If when={props.detail}>
        {(detail) => <Txt size="small" tone="2" lines={1} tabular>{detail()}</Txt>}
      </If>
    </View>
  );
}

export function HintPanel(props: { placement?: "top" | "left"; align?: "start" | "center" | "end"; size: PanelSize; children: JSX.Element }) {
  return (
    <BaseTooltip placement={props.placement ?? "left"} align={props.align ?? "start"} offset={12} margin={hoverMargin()} delay={HOVER_DELAY}
      class={`${corner.card} ${hintSurface} p-2 ${popupFade}`} style={{ width: panelWidth(props.size) }}
      startingClass={popupStart()}>
      <FreshRow>{props.children}</FreshRow>
    </BaseTooltip>
  );
}

export type HoverCardProps = {
  open: boolean;
  trigger: JSX.Element;
  content: () => JSX.Element;
  size?: PanelSize;
  dense?: boolean;
  compact?: boolean;
  placement?: "left" | "right" | "top" | "bottom";
  onOpenChange: (open: boolean) => void;
  onYield?: () => void;
};

export function HoverCardTip(props: Omit<HoverCardProps, "trigger"> & { suppressed?: boolean; testID?: string }) {
  const popup = () => props.compact ? corner.row : corner.card;
  return (
    <BaseTooltip
      testID={props.testID}
      open={props.open}
      onOpenChange={(event) => props.onOpenChange(event.open)}
      placement={props.placement ?? "right"}
      align="start"
      offset={props.compact ? 6 : 10}
      margin={props.compact ? 8 : hoverMargin()}
      delay={props.compact ? 0 : HOVER_DELAY}
      class={`${hintSurface} ${popup()} px-2.5 ${popupFade}`}
      classList={{ hidden: props.suppressed === true, "py-1": props.dense === true, "py-1.5": !props.dense }}
      style={{ maxWidth: hoverWidth(), width: props.size ? panelWidth(props.size) : undefined }}
      startingClass={popupStart()}
    >
      <If when={props.open}><FreshRow>{props.content()}</FreshRow></If>
    </BaseTooltip>
  );
}

export function HoverCard(props: HoverCardProps) {
  const nested = signal<TipProps | null>(null);
  watch(() => nested() !== null, (yields) => { if (yields) props.onYield?.(); });
  return (
    <NestedTip.Provider value={nested}>
      <View tooltip={<HoverCardTip {...props} suppressed={nested() !== null} />}>
        {props.trigger}
      </View>
    </NestedTip.Provider>
  );
}
