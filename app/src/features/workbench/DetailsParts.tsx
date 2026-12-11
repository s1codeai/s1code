import { signal, View, type JSX } from "nsh";
import { tn } from "../../i18n/format";
import { Chevron, ease, layoutNext, Swap, type SwapKind } from "../../ui/motion";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Menu } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { focusRing, type Tone } from "../../ui/styles";
import { MiddleTxt, Txt } from "../../ui/Txt";

export function Divider() {
  return <View class="-mx-1.5 my-1.5 h-px bg-line-1" />;
}

export function MoreNote(props: { count: number }) {
  return (
    <View class="px-2.5 py-1">
      <Txt size="small" tone="4">
        {tn("details.moreSessions", props.count)}
      </Txt>
    </View>
  );
}

const rowSurface = "rounded-lg transition-colors duration-100 hover:bg-surface-2 active:bg-surface-2 aria-expanded:bg-surface-2";
const splitSurface = "group w-full flex-row items-center rounded-lg transition-colors duration-100 hover:bg-surface-2";
const pillSurface = "group h-7 max-w-full shrink flex-row items-center rounded-full border border-line-2 bg-raised";
const rowFocus = `${focusRing} ring-inset ring-offset-1`;

const stateOf = (props: { busy?: boolean; success?: boolean; icon: IconName }) => {
  if (props.busy) return "busy";
  return props.success ? "success" : props.icon;
};

const settleKind = (next: unknown): SwapKind => (next === "success" ? "pop" : "fade");

function RowChevron(props: { compact?: boolean; open?: boolean }) {
  return (
    <View class="shrink-0 items-center justify-center" classList={{ "min-h-8 w-8": !props.compact, "h-[26px] w-7": props.compact === true }}>
      <View class={`transition-transform ${ease.snap}`} classList={{ "rotate-180": props.open === true }}>
        <Icon name="chevron-down" size={props.compact ? 14 : 16} tone="3" />
      </View>
    </View>
  );
}

function PillBody(props: { icon: IconName; label: string; detail?: JSX.Element; busy?: boolean; success?: boolean }) {
  return (
    <View class="h-[26px] min-w-0 flex-row items-center gap-1.5 pl-2.5 pr-2">
      <Swap value={stateOf(props)} kind={settleKind}>
        <If when={props.busy} else={<Icon name={props.icon} size={14} tone={props.success ? "success" : "3"} hoverTone="1" />}>
          <Glyph kind="spin" />
        </If>
      </Swap>
      <Swap value={props.label} kind="fade" class="min-w-0 shrink">
        <Txt tone="2" hoverTone="1" lines={1} shrink>{props.label}</Txt>
      </Swap>
      {props.detail}
    </View>
  );
}

function RowBody(props: {
  icon: IconName; iconTone?: Tone; label: string; note?: string; detail?: JSX.Element; busy?: boolean; success?: boolean; middle?: boolean;
}) {
  return (
    <View class="h-8 w-full flex-row items-center gap-2.5 px-2.5">
      <Swap value={stateOf(props)} kind={settleKind}>
        <If when={props.busy} else={<Icon name={props.icon} size={16} tone={props.success ? "success" : props.iconTone ?? "3"} hoverTone={props.iconTone ? undefined : "1"} />}>
          <Glyph kind="spin" />
        </If>
      </Swap>
      <View class="min-w-0 flex-1" classList={{ "flex-row items-center gap-2": Boolean(props.note) }}>
        <Swap value={props.label} kind="fade" class="min-w-0">
          <If when={props.middle} else={<Txt tone="1" lines={1}>{props.label}</Txt>}>
            <MiddleTxt tone="1" value={props.label} tail={10} />
          </If>
        </Swap>
        <If when={props.note}>
          {(note) => <Txt size="small" tone="4" lines={1} shrink>{note()}</Txt>}
        </If>
      </View>
      {props.detail}
    </View>
  );
}

export function DetailRow(props: {
  icon: IconName;
  iconTone?: Tone;
  label: string;
  note?: string;
  accessibilityLabel?: string;
  detail?: JSX.Element;
  testID?: string;
  tooltip?: string;
  onPress?: () => void;
}) {
  const body = () => <RowBody icon={props.icon} iconTone={props.iconTone} label={props.label} note={props.note} detail={props.detail} />;
  return (
    <If when={props.onPress} else={<View testID={props.testID}>{body()}</View>}>
      {(press) => (
        <Pressable
          label={props.accessibilityLabel ?? props.label}
          shape="detail"
          testID={props.testID}
          tooltip={props.tooltip ? <Tip label={props.tooltip} placement="top" detailRow /> : undefined}
          onPress={press()}
        >
          {body()}
        </Pressable>
      )}
    </If>
  );
}

export function MetaRow(props: { text: string; tone?: Tone; testID?: string; children?: JSX.Element }) {
  return (
    <View testID={props.testID} class="h-7 w-full flex-row items-center gap-2 pb-1 pl-9 pr-2.5">
      <Txt size="small" tone={props.tone ?? "3"} lines={1} grow>{props.text}</Txt>
      {props.children}
    </View>
  );
}

export function MenuRow(props: { testID: string; children: JSX.Element }) {
  return (
    <View testID={props.testID} class={`group h-8 w-full flex-row items-center gap-2.5 pl-2.5 ${rowSurface} ${rowFocus}`}>
      {props.children}
      <RowChevron />
    </View>
  );
}

export function SectionHeader(props: {
  icon: IconName;
  label: string;
  accessibilityLabel: string;
  testID: string;
  open: boolean;
  chevron: boolean;
  disabled?: boolean;
  tooltip?: JSX.Element;
  onToggle: () => void;
  children: JSX.Element;
}) {
  return (
    <Pressable
      shape="row"
      label={props.accessibilityLabel}
      testID={props.testID}
      expanded={props.open}
      disabled={props.disabled}
      tooltip={props.tooltip}
      onPress={() => {
        layoutNext();
        props.onToggle();
      }}
    >
      <View class="h-8 w-full flex-row items-center gap-1.5 px-2.5">
        <View class="mr-1 shrink-0">
          <Icon name={props.icon} size={16} tone="3" hoverTone="1" />
        </View>
        <Txt tone="1">
          {props.label}
        </Txt>
        <If when={props.chevron}>
          <Chevron open={props.open} small tone="4" />
        </If>
        <View class="flex-1" />
        {props.children}
      </View>
    </Pressable>
  );
}

export function SplitRow(props: {
  icon: IconName;
  label: string;
  note?: string;
  accessibilityLabel?: string;
  tooltip?: string;
  disabled?: boolean;
  testID?: string;
  menuLabel: string;
  menuTooltip?: string;
  menuDisabled?: boolean;
  menuHidden?: boolean;
  menuTestID?: string;
  triggerTestID?: string;
  busy?: boolean;
  success?: boolean;
  steady?: boolean;
  middle?: boolean;
  compact?: boolean;
  detail?: JSX.Element;
  onPress?: () => void;
  renderControl?: (body: JSX.Element) => JSX.Element;
  onMenuOpen?: () => void;
  children: JSX.Element;
}) {
  const open = signal(false);
  const changeOpen = (next: boolean) => {
    open.set(next);
    if (next) props.onMenuOpen?.();
  };
  const menuOpen = () => open();
  const menuOff = () => props.menuDisabled === true && !open();
  const compact = () => props.compact === true;
  const body = compact()
    ? <PillBody icon={props.icon} label={props.label} detail={props.detail} busy={props.busy} success={props.success} />
    : <RowBody icon={props.icon} label={props.label} note={props.note}
      detail={props.detail} busy={props.busy} success={props.success} middle={props.middle} />;
  const menuTip = () => props.menuTooltip && !menuOpen() ? <Tip label={props.menuTooltip} placement="top" detailRow /> : undefined;
  const tip = () => {
    const text = props.tooltip ?? (compact() ? props.note : undefined);
    return text && text !== props.label ? text : undefined;
  };
  return (
    <View class={compact() ? pillSurface : splitSurface}
      classList={{ "bg-surface-2": !compact() && (props.busy === true || menuOpen()) }}>
      <View class="min-w-0 flex-row items-stretch" classList={{ "min-h-8 flex-1": !compact(), shrink: compact() }}>
        <If when={props.renderControl} else={
          <Pressable
            shape={compact() ? "pillPrimary" : "detailPrimary"}
            keepDisabledOpacity={props.busy || props.success || props.steady}
            label={props.accessibilityLabel ?? props.label}
            testID={props.testID}
            disabled={props.disabled}
            tooltip={tip() ? <Tip label={tip() ?? ""} placement={compact() ? "bottom" : "top"} detailRow={!compact()} /> : undefined}
            onPress={() => { if (!props.disabled) props.onPress?.(); }}
          >
            {body}
          </Pressable>
        }>
          {(render) => render()(body)}
        </If>
      </View>
      <If when={!props.menuHidden}>
        <View class="h-4 w-px shrink-0 bg-line-1 transition-opacity duration-100"
          classList={{ "opacity-0": !compact() && !menuOpen(), "group-hover:opacity-100": !compact() }} />
        <If when={menuOff()} else={
          <Menu
            label={props.menuLabel}
            align="end"
            width={compact() ? "default" : "details"}
            testID={props.menuTestID}
            onOpenChange={changeOpen}
            trigger={
              <View testID={props.triggerTestID} accessibilityLabel={props.menuLabel} tooltip={menuTip()}
                class={`shrink-0 transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3 aria-expanded:bg-surface-2 ${rowFocus}`}
                classList={{ "rounded-r-lg": !compact(), "rounded-r-full": compact() }}>
                <RowChevron compact={compact()} open={menuOpen()} />
              </View>
            }
          >
            {props.children}
          </Menu>
        }>
          <Pressable shape={compact() ? "pillArrow" : "detailArrow"} label={props.menuLabel} disabled keepDisabledOpacity={props.steady}
            testID={props.triggerTestID} tooltip={menuTip()} onPress={() => {}}>
            <RowChevron compact={compact()} />
          </Pressable>
        </If>
      </If>
    </View>
  );
}
