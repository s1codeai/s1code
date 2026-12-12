import { cleanup, context, Scroll, signal, View, type JSX, type Signal } from "nsh";
import { HoverCard as BaseHoverCard, Tooltip as BaseTooltip } from "nsh/base";
import { Kbd } from "./Kbd";
import { hoverHeight, hoverMargin, hoverWidth } from "./layout";
import { Txt } from "./Txt";
import { hintSurface, type Tone } from "./styles";

export type TipProps = {
  label: string;
  detail?: string;
  detailRow?: boolean;
  shortcut?: string;
  placement?: "top" | "bottom" | "left" | "right";
};

const NestedTip = context<Signal<TipProps | null> | null>(null);

export function Tip(props: TipProps) {
  const nested = NestedTip();
  const release = () => {
    if (nested?.() === props) nested.set(null);
  };
  if (nested) cleanup(release);
  const detail = () => props.detail !== props.label ? props.detail : undefined;
  return (
    <BaseTooltip
      placement={props.placement ?? "bottom"}
      margin={hoverMargin()}
      onOpenChange={({ open }) => open ? nested?.set(props) : release()}
      offset={6}
      delay={props.detailRow ? 600 : 450}
      class={`flex-row items-center gap-3 rounded-lg ${hintSurface} duration-100`}
      style={{ maxWidth: hoverWidth() }}
      classList={{
        "pl-[9px] pr-[7px]": props.shortcut !== undefined,
        "px-[9px]": props.shortcut === undefined,
        "py-[5px]": !detail(),
        "py-1.5": !!detail(),
        "transition-all": props.detailRow === true,
        "transition-opacity": props.detailRow !== true,
      }}
      startingClass={props.detailRow ? "opacity-0 scale-[0.98]" : "opacity-0"}
      endingClass={props.detailRow ? "opacity-0 scale-[0.98]" : "opacity-0"}
    >
      <View class="min-w-0 shrink gap-0.5">
        <Txt weight={detail() ? "medium" : "normal"}>{props.label}</Txt>
        <If when={detail()}>
          {(text) => <Txt size="small" tone="2" tabular>{text()}</Txt>}
        </If>
      </View>
      <If when={props.shortcut}>{(keys) => <Kbd keys={keys()} />}</If>
    </BaseTooltip>
  );
}

export function HoverLine(props: { leading: JSX.Element; label: string; tone?: Tone }) {
  return (
    <View class="min-w-0 flex-row items-start gap-2">
      <View class="h-[18px] w-3.5 shrink-0 items-center justify-center">{props.leading}</View>
      <Txt size="small" tone={props.tone ?? "2"} shrink>{props.label}</Txt>
    </View>
  );
}

export function HoverBody(props: { children: JSX.Element; contentClass?: string }) {
  return (
    <Scroll class="min-h-0 min-w-0" contentClass={props.contentClass} style={{ maxHeight: hoverHeight() }}>
      {props.children}
    </Scroll>
  );
}

export type HoverCardProps = {
  open: boolean;
  trigger: JSX.Element;
  title: string;
  children: JSX.Element;
  compact?: boolean;
  placement?: "left" | "right";
  onOpenChange: (open: boolean) => void;
};

export function HoverCard(props: HoverCardProps) {
  const nested = signal<TipProps | null>(null);
  const popup = () => props.compact ? "rounded-lg duration-75" : "rounded-(--radius-menu) duration-100";
  return (
    <NestedTip.Provider value={nested}>
      <BaseHoverCard
        open={props.open}
        onOpenChange={(event) => props.onOpenChange(event.open)}
        placement={props.placement ?? "right"}
        align={props.compact ? "center" : "start"}
        offset={props.compact ? 6 : 10}
        margin={hoverMargin()}
        openDelay={props.compact ? 0 : 550}
        closeDelay={props.compact ? 0 : 100}
        trigger={props.trigger}
        popupClass={nested() ? "hidden" : `${hintSurface} ${popup()} transition-opacity`}
        popupStyle={{ maxWidth: hoverWidth() }}
        popupStartingClass="opacity-0"
        popupEndingClass="opacity-0"
      >
        <HoverBody contentClass={props.compact ? "gap-1 px-2.5 py-2" : "gap-1.5 px-3 py-2.5"}>
          <Txt size={props.compact ? "small" : "ui"} weight="medium">{props.title}</Txt>
          {props.children}
        </HoverBody>
      </BaseHoverCard>
    </NestedTip.Provider>
  );
}
