import { View, type JSX } from "nsh";
import { tn } from "../../i18n/format";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Menu } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";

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

function RowChevron() {
  return (
    <View class="h-8 w-7 shrink-0 items-center justify-center">
      <Icon name="chevron-down" size={12} tone="4" />
    </View>
  );
}

function RowBody(props: { icon: IconName; label: string; detail?: JSX.Element }) {
  return (
    <View class="h-8 w-full flex-row items-center gap-2.5 px-2.5">
      <Icon name={props.icon} size={14} tone="3" hoverTone="1" />
      <Txt tone="2" hoverTone="1" lines={1} grow>
        {props.label}
      </Txt>
      {props.detail}
    </View>
  );
}

export function DetailRow(props: {
  icon: IconName;
  label: string;
  detail?: JSX.Element;
  testID?: string;
  tooltip?: string;
  onPress?: () => void;
}) {
  const body = <RowBody icon={props.icon} label={props.label} detail={props.detail} />;
  return (
    <If when={props.onPress} else={<View testID={props.testID}>{body}</View>}>
      {(press) => (
        <Pressable
          shape="row"
          label={props.label}
          testID={props.testID}
          tooltip={props.tooltip ? <Tip label={props.tooltip} placement="bottom" /> : undefined}
          onPress={press()}
        >
          {body}
        </Pressable>
      )}
    </If>
  );
}

export function MenuRow(props: { testID: string; children: JSX.Element }) {
  return (
    <View testID={props.testID} class="group h-8 w-full flex-row items-center gap-2.5 rounded-md pl-2.5 transition-colors duration-100 hover:bg-surface-2 aria-expanded:bg-surface-2">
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
  accessibilityLabel?: string;
  tooltip?: string;
  disabled?: boolean;
  testID?: string;
  menuLabel: string;
  menuTestID?: string;
  triggerTestID?: string;
  busy?: boolean;
  detail?: JSX.Element;
  onPress?: () => void;
  renderControl?: (body: JSX.Element) => JSX.Element;
  children: JSX.Element;
}) {
  const body = <RowBody icon={props.icon} label={props.label} detail={props.detail} />;
  return (
    <View class="group h-8 w-full flex-row items-center rounded-md transition-colors duration-100 hover:bg-surface-2">
      <View class="h-8 min-w-0 flex-1 flex-row">
        <If when={props.renderControl} else={<Pressable
          shape="fill"
          label={props.accessibilityLabel ?? props.label}
          testID={props.testID}
          disabled={props.disabled}
          tooltip={props.tooltip ? <Tip label={props.tooltip} placement="bottom" /> : undefined}
          onPress={props.onPress ?? (() => {})}
        >
          {body}
        </Pressable>}>
          {(render) => render()(body)}
        </If>
      </View>
      <View class="h-4 w-px shrink-0 bg-line-1 opacity-0 transition-opacity duration-100 group-hover:opacity-100" />
      <Menu
        label={props.menuLabel}
        align="end"
        testID={props.menuTestID}
        trigger={
          <View testID={props.triggerTestID} class="h-8 w-7 shrink-0 items-center justify-center rounded-md hover:bg-surface-3 aria-expanded:bg-surface-3">
            <If when={props.busy} else={<Icon name="chevron-down" size={12} tone="4" />}>
              <Icon name="loader" size={14} tone="3" />
            </If>
          </View>
        }
      >
        {props.children}
      </Menu>
    </View>
  );
}
