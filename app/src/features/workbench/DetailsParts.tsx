import { signal, View, type JSX } from "nsh";
import { tn } from "../../i18n/format";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Menu } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { focusRing, type Tone } from "../../ui/styles";
import { MiddleTxt, Txt } from "../../ui/Txt";

export function Divider() {
  return <View class="mx-1 my-1 h-px bg-line-1" />;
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
const splitSurface = "rounded-lg transition-colors duration-100";
const pillSurface = "group h-7 max-w-full shrink flex-row items-center rounded-full border border-line-2 bg-raised";
const rowFocus = `${focusRing} ring-inset ring-offset-1`;

function RowChevron(props: { compact?: boolean }) {
  return (
    <View class="shrink-0 items-center justify-center" classList={{ "min-h-8 w-8": !props.compact, "h-[26px] w-7": props.compact === true }}>
      <Icon name="chevron-down" size={props.compact ? 14 : 16} tone={props.compact ? "3" : "4"} />
    </View>
  );
}

function PillBody(props: { icon: IconName; label: string; detail?: JSX.Element; busy?: boolean; success?: boolean }) {
  return (
    <View class="h-[26px] min-w-0 flex-row items-center gap-1.5 pl-2.5 pr-2">
      <If when={props.busy} else={<Icon name={props.icon} size={14} tone={props.success ? "success" : "3"} hoverTone="1" />}>
        <Glyph kind="spin" />
      </If>
      <Txt tone="2" hoverTone="1" lines={1} shrink>{props.label}</Txt>
      {props.detail}
    </View>
  );
}

function RowBody(props: {
  icon: IconName; iconTone?: Tone; label: string; subtitle?: string; detail?: JSX.Element; busy?: boolean; success?: boolean; middle?: boolean;
}) {
  return (
    <View class="min-h-8 w-full flex-row items-center gap-2.5 px-2.5" classList={{ "py-1": Boolean(props.subtitle) }}>
      <If when={props.busy} else={<Icon name={props.icon} size={16} tone={props.success ? "success" : props.iconTone ?? "3"} hoverTone={props.iconTone ? undefined : "1"} />}>
        <Glyph kind="spin" />
      </If>
      <View class="min-w-0 flex-1">
        <If when={props.middle} else={<Txt tone="2" hoverTone="1" weight="medium" lines={1}>{props.label}</Txt>}>
          <MiddleTxt tone="2" hoverTone="1" weight="medium" value={props.label} />
        </If>
        <If when={props.subtitle}>
          {(subtitle) => <Txt lines={1} size="small" tone="3">{subtitle()}</Txt>}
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
  accessibilityLabel?: string;
  detail?: JSX.Element;
  action?: JSX.Element;
  testID?: string;
  rowTestID?: string;
  tooltip?: string;
  onPress?: () => void;
}) {
  const body = <RowBody icon={props.icon} iconTone={props.iconTone} label={props.label} detail={props.detail} />;
  const row = (
    <If when={props.onPress} else={<View testID={props.testID}>{body}</View>}>
      {(press) => (
        <Pressable
          label={props.accessibilityLabel ?? props.label}
          shape="detail"
          testID={props.testID}
          tooltip={props.tooltip ? <Tip label={props.tooltip} detailRow /> : undefined}
          onPress={press()}
        >
          {body}
        </Pressable>
      )}
    </If>
  );
  return (
    <If when={props.action} else={row}>
      {(action) => (
        <View testID={props.rowTestID} class="min-h-8 w-full min-w-0 flex-row items-center gap-1">
          <View class="min-w-0 flex-1">{row}</View>
          {action()}
        </View>
      )}
    </If>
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
      onPress={props.onToggle}
    >
      <View class="h-8 w-full flex-row items-center gap-1.5 px-2.5">
        <View class="mr-1 shrink-0">
          <Icon name={props.icon} size={14} tone="3" hoverTone="1" />
        </View>
        <Txt tone="2" hoverTone="1">
          {props.label}
        </Txt>
        <If when={props.chevron}>
          <Icon name={props.open ? "chevron-down" : "chevron-right"} size={12} tone="4" />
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
  subtitle?: string;
  accessibilityLabel?: string;
  tooltip?: string;
  disabled?: boolean;
  testID?: string;
  menuLabel: string;
  menuTooltip?: string;
  menuDisabled?: boolean;
  menuTestID?: string;
  triggerTestID?: string;
  busy?: boolean;
  success?: boolean;
  middle?: boolean;
  compact?: boolean;
  detail?: JSX.Element;
  onPress?: () => void;
  renderControl?: (body: JSX.Element) => JSX.Element;
  children: JSX.Element;
}) {
  const open = signal(false);
  const menuOpen = () => open() && !props.menuDisabled;
  const compact = () => props.compact === true;
  const body = compact()
    ? <PillBody icon={props.icon} label={props.label} detail={props.detail} busy={props.busy} success={props.success} />
    : <RowBody icon={props.icon} label={props.label} subtitle={props.subtitle}
      detail={props.detail} busy={props.busy} success={props.success} middle={props.middle} />;
  const menuTip = () => props.menuTooltip && !menuOpen() ? <Tip label={props.menuTooltip} detailRow /> : undefined;
  const tip = () => {
    const text = props.tooltip ?? (compact() ? props.subtitle : undefined);
    return text && text !== props.label ? text : undefined;
  };
  return (
    <View class={compact() ? pillSurface : `group w-full flex-row items-center ${splitSurface}`}
      classList={{ "bg-surface-2": props.busy === true && !compact() }}>
      <View class="min-w-0 flex-row items-stretch" classList={{ "min-h-8 flex-1": !compact(), shrink: compact() }}>
        <If when={props.renderControl} else={
          <Pressable
            shape={compact() ? "pillPrimary" : "detailPrimary"}
            keepDisabledOpacity={props.busy || Boolean(props.subtitle)}
            label={props.accessibilityLabel ?? props.label}
            testID={props.testID}
            disabled={props.disabled}
            tooltip={tip() ? <Tip label={tip() ?? ""} detailRow={!compact()} /> : undefined}
            onPress={() => { if (!props.disabled) props.onPress?.(); }}
          >
            {body}
          </Pressable>
        }>
          {(render) => render()(body)}
        </If>
      </View>
      <View class="h-4 w-px shrink-0 bg-line-1 transition-opacity duration-100"
        classList={{ "opacity-0": !compact() && !menuOpen(), "group-hover:opacity-100": !compact() }} />
      <If when={props.menuDisabled} else={
        <Menu
          label={props.menuLabel}
          align="end"
          testID={props.menuTestID}
          onOpenChange={open.set}
          trigger={
            <View testID={props.triggerTestID} accessibilityLabel={props.menuLabel} tooltip={menuTip()}
              class={`shrink-0 transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3 aria-expanded:bg-surface-2 ${rowFocus}`}
              classList={{ "rounded-r-lg": !compact(), "rounded-r-full": compact() }}>
              <RowChevron compact={compact()} />
            </View>
          }
        >
          {props.children}
        </Menu>
      }>
        <Pressable shape={compact() ? "pillArrow" : "detailArrow"} label={props.menuLabel} disabled testID={props.triggerTestID} tooltip={menuTip()} onPress={() => {}}>
          <RowChevron compact={compact()} />
        </Pressable>
      </If>
    </View>
  );
}
