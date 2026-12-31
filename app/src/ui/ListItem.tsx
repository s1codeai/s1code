import { computed, context, createMotion, signal, View, type JSX, type PressEvent, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { watch } from "../lib/reactive";
import { Icon } from "./Icon";
import { control, corner } from "./control";
import { ControlRow } from "./ControlRow";
import { Chevron, FoldCount, HoverFade, motionEnabled } from "./motion";
import { scrollEdges } from "./scrollEdges";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { rowHold, RowHold } from "./RowHold";
import { Txt } from "./Txt";
import { focusRing } from "./styles";

export type Disclosure = {
  open: boolean;
  label: string;
  keepLeading?: boolean;
  testID?: string;
  onToggle: () => void;
};

type RowEdge = "pane" | "content";

const rowEdges = {
  pane: { pads: "pl-2 pr-1.5", overlay: "overlay" },
  content: { pads: "px-2", overlay: "contentOverlay" },
} as const satisfies Record<RowEdge, { pads: string; overlay: string }>;

export type ListItemProps = {
  label: string;
  accessibilityLabel?: string;
  foldedCount?: number;
  icon?: IconName;
  hoverChevronOpen?: boolean;
  leading?: JSX.Element;
  description?: JSX.Element;
  accessory?: JSX.Element;
  focusable?: boolean;
  mark?: { rest?: JSX.Element; action?: JSX.Element };
  trailing?: JSX.Element;
  trailingLabel?: JSX.Element;
  actions?: JSX.Element;
  actionsOverlay?: boolean;
  scrollLabel?: boolean;
  actionsPinned?: boolean;
  holdHover?: boolean;
  tooltip?: JSX.Element;
  tone?: "1" | "2" | "3";
  hint?: JSX.Element;
  disclosure?: Disclosure;
  indent?: boolean;
  dense?: boolean;
  lit?: boolean;
  card?: boolean;
  edge?: RowEdge;
  selected?: boolean;
  disabled?: boolean;
  testID?: string;
  editor?: JSX.Element;
  onPress?: (event: PressEvent) => void;
  onPressDown?: () => void;
  buttonRef?: (button: ViewRef) => void;
};

export const NavRows = context(false);

const rowIconSize = (nav: boolean) => (nav ? 18 : 16);

function rowLook(nav: boolean, indent: boolean, dense: boolean) {
  const narrow = isNarrow();
  return {
    "h-11": narrow,
    [control[32].height]: !narrow && nav && !dense,
    [control[28].height]: !narrow && (!nav || dense),
    [corner.box]: narrow || (nav && !dense),
    [corner.row]: !narrow && (!nav || dense),
    "gap-2": narrow || !nav,
    "gap-2.5": !narrow && nav,
    "pl-8": indent && !nav,
    "pl-9": indent && nav,
  };
}

function buttonLook(props: ListItemProps, nav: boolean) {
  if (props.card) return { [`min-h-14 gap-2.5 py-2 ${corner.card}`]: true };
  if (props.description) return { [`min-h-11 gap-2 py-1.5 ${corner.row}`]: true, "pl-8": props.indent === true };
  return rowLook(nav, props.indent === true, props.dense === true);
}

function rowPads(props: ListItemProps) {
  if (props.card) return "bg-surface-1 px-3";
  return rowEdges[props.edge ?? "pane"].pads;
}

function EditingRow(props: ListItemProps & { editor: JSX.Element }) {
  const nav = NavRows();
  return (
    <View
      testID={props.testID}
      class="w-full flex-row items-center bg-surface-3 pl-2 pr-1.5"
      classList={rowLook(nav, props.indent === true, props.dense === true)}
    >
      <If when={props.icon}>{(name) => <Icon name={name()} size={rowIconSize(nav)} tone="3" />}</If>
      {props.leading}
      {props.editor}
    </View>
  );
}

export function ListItem(props: ListItemProps) {
  return (
    <If when={props.editor} else={<ListButton {...props} />}>
      {(editor) => <EditingRow {...props} editor={editor()} />}
    </If>
  );
}

function Leading(props: { leading?: JSX.Element; disclosure?: Disclosure; rowHovered: boolean; rowFocused: boolean }) {
  const slotHovered = signal(false);
  const nav = NavRows();
  const chevron = () => {
    const disclosure = props.disclosure;
    if (!disclosure || isNarrow()) return undefined;
    const shown = disclosure.keepLeading === true ? slotHovered() : props.rowHovered;
    return shown || props.rowFocused ? disclosure : undefined;
  };
  return (
    <If when={props.disclosure} else={props.leading}>
      <View testID="row-leading" class="shrink-0" onMouseEnter={() => slotHovered.set(true)} onMouseLeave={() => slotHovered.set(false)}>
        <If when={chevron()} else={props.leading}>
          {(disclosure) => (
            <BaseButton
              testID={disclosure().testID}
              accessibilityLabel={disclosure().label}
              expanded={disclosure().open}
              onPress={disclosure().onToggle}
              class={`shrink-0 items-center justify-center ${corner.glyph} ${nav ? "size-[18px]" : "size-4"} ${focusRing}`}
            >
              <Chevron open={disclosure().open} size={rowIconSize(nav)} tone="3" hoverTone="1" />
            </BaseButton>
          )}
        </If>
      </View>
    </If>
  );
}

function ScrollingLabel(props: Pick<ListItemProps, "label" | "tone"> & { size: "nav" | "ui" }) {
  const edges = scrollEdges("horizontal", 12);
  const motion = createMotion();
  const ended = signal(false);
  watch(computed(edges.limit), (distance) => {
    ended.set(false);
    if (distance <= 0.5) return;
    void motion.play({
      keyframes: { translateX: [0, -distance] },
      duration: Math.max(480, Math.round(distance * 1000 / 32)),
      easing: "linear",
    }).then(({ finished }) => { if (finished) ended.set(true); });
    return () => motion.reset();
  });
  return (
    <View class="min-w-0 flex-1 flex-row overflow-hidden whitespace-nowrap" onLayout={edges.view}
      style={edges.style(ended() ? edges.limit() : edges.limit() / 2)}>
      <View class="shrink-0 flex-row" testID="scrolling-label" onLayout={edges.content} style={motion.style}>
        <Txt size={props.size} tone={props.tone ?? "2"} hoverTone="1">{props.label.replace(/[\r\n]+/g, " ")}</Txt>
      </View>
    </View>
  );
}

function ListButton(props: ListItemProps) {
  const hovered = signal(false);
  const focused = signal(false);
  const pressed = signal(false);
  const hold = rowHold();
  const nav = NavRows();
  const sidebarRow = () => nav && (props.selected !== undefined || props.hoverChevronOpen !== undefined);
  const labelSize = nav ? "nav" : "ui";
  const showActions = computed(() => (hovered() || focused() || isNarrow() || hold.pinned() || props.actionsPinned === true) && props.actions !== undefined);
  const overlaid = () => props.actionsOverlay === true && !isNarrow();
  const hasTrailing = () => props.mark !== undefined || props.trailing !== undefined || props.trailingLabel !== undefined;
  return (
    <View
      role="button"
      ref={props.buttonRef}
      testID={props.testID}
      disabled={props.disabled}
      accessibilityState={{ selected: props.selected ?? props.lit, expanded: props.hoverChevronOpen }}
      focusable={props.focusable}
      accessibilityLabel={props.accessibilityLabel ?? props.label}
      tooltip={props.tooltip}
      onPress={props.onPress}
      onPressDown={() => { props.onPressDown?.(); pressed.set(true); }}
      onPressUp={() => pressed.set(false)}
      onFocusIn={() => focused.set(true)}
      onFocusOut={() => focused.set(false)}
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => { if (!props.holdHover) hovered.set(false); }}
      class={`group w-full flex-row items-center ${focusRing} disabled:opacity-40 ${rowPads(props)}`}
      classList={{
        ...buttonLook(props, nav),
        "selected:bg-surface-3": props.lit === undefined,
        "hover:bg-surface-2": props.lit === undefined && !sidebarRow() && !props.disabled,
        "bg-surface-2": props.lit ?? (!props.selected && !props.disabled && (hold.held() || (sidebarRow() && (hovered() || pressed())))),
      }}
    >
      <If when={!props.card}><View class="absolute inset-x-0 -inset-y-px" /></If>
      <RowHold hold={hold}>
        <If when={props.icon}>
          {(name) => (
            <If when={props.hoverChevronOpen !== undefined} else={<Icon name={name()} size={rowIconSize(nav)} tone="3" hoverTone="1" />}>
              <View class="relative shrink-0">
                <HoverFade shown={!hovered()}>
                  <Icon name={name()} size={rowIconSize(nav)} tone="3" hoverTone="1" />
                </HoverFade>
                <HoverFade shown={hovered()} class="absolute inset-0">
                  <Chevron open={props.hoverChevronOpen === true} size={rowIconSize(nav)} tone="3" hoverTone="1" />
                </HoverFade>
              </View>
            </If>
          )}
        </If>
        <Leading leading={props.leading} disclosure={props.disclosure} rowHovered={hovered()} rowFocused={focused()} />
        <If when={props.description} else={
          <If when={props.scrollLabel && hovered() && motionEnabled()} else={
            <If when={props.foldedCount !== undefined} else={<Txt size={labelSize} grow lines={1} fade tone={props.tone ?? "2"} hoverTone="1">{props.label}</Txt>}>
              <View class="min-w-0 flex-1 flex-row items-center">
                <Txt size={labelSize} shrink lines={1} tone={props.tone ?? "2"} hoverTone="1">{props.label}</Txt>
                <FoldCount open={props.hoverChevronOpen === true} class="pl-2">
                  <Txt testID="row-note" size={labelSize} tone="4" lines={1} tabular>{String(props.foldedCount)}</Txt>
                </FoldCount>
              </View>
            </If>
          }>
            <ScrollingLabel label={props.label} size={labelSize} tone={props.tone} />
          </If>
        }>
          <View class="min-w-0 flex-1">
            <View class="min-w-0 flex-row items-baseline gap-1.5">
              <Txt size={labelSize} grow lines={1} fade tone={props.tone ?? "2"} hoverTone="1">{props.label}</Txt>
            </View>
            {props.description}
          </View>
        </If>
        {props.accessory}
        <If when={showActions() && !overlaid()}>
          <ControlRow height={24} place="end">{props.actions}</ControlRow>
        </If>
        <If when={hasTrailing() && (!showActions() || overlaid())}>
          <View class="shrink-0 flex-row items-center gap-1">
            <If when={props.mark}>
              {(mark) => (
                <View testID="row-mark" class="size-4 shrink-0 items-center justify-center" classList={{ "mr-2": props.trailing !== undefined }}>
                  <If when={showActions() && mark().action} else={mark().rest}>{(action) => <ControlRow height={24}>{action()}</ControlRow>}</If>
                </View>
              )}
            </If>
            {props.trailing}
            <If when={props.trailingLabel}>
              <View classList={{ "opacity-0": showActions() }}>{props.trailingLabel}</View>
            </If>
          </View>
        </If>
        <If when={showActions() && overlaid()}>
          <ControlRow height={24} place={rowEdges[props.edge ?? "pane"].overlay}>{props.actions}</ControlRow>
        </If>
        <If when={hovered() && !isNarrow() && props.hint}>
          <View class="shrink-0 flex-row items-center">{props.hint}</View>
        </If>
      </RowHold>
    </View>
  );
}
