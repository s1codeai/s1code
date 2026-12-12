import { signal, View, type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import { Chevron } from "./motion";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { Txt } from "./Txt";
import { focusRing } from "./styles";

export type Disclosure = {
  open: boolean;
  label: string;
  testID?: string;
  onToggle: () => void;
};

export type ListItemProps = {
  label: string;
  icon?: IconName;
  hoverIcon?: IconName;
  leading?: JSX.Element;
  description?: JSX.Element;
  accessory?: JSX.Element;
  focusable?: boolean;
  trailing?: JSX.Element;
  actions?: JSX.Element;
  actionsPinned?: boolean;
  tooltip?: JSX.Element;
  tone?: "1" | "2" | "3";
  hint?: JSX.Element;
  disclosure?: Disclosure;
  indent?: boolean;
  selected?: boolean;
  disabled?: boolean;
  testID?: string;
  editor?: JSX.Element;
  onPress?: () => void;
  onPressDown?: () => void;
  buttonRef?: (button: ViewRef) => void;
};

function EditingRow(props: ListItemProps & { editor: JSX.Element }) {
  return (
    <View
      testID={props.testID}
      class="w-full flex-row items-center gap-2 rounded-(--radius-row) bg-surface-3 pl-2 pr-2"
      classList={{
        "h-7": !isNarrow(),
        "h-11": isNarrow(),
        "pl-8": props.indent === true,
      }}
    >
      <If when={props.icon}>{(name) => <Icon name={name()} tone="3" />}</If>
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

function ListButton(props: ListItemProps) {
  const hovered = signal(false);
  const showActions = () => props.actions !== undefined && (hovered() || isNarrow() || props.actionsPinned === true);
  return (
    <BaseButton
      ref={props.buttonRef}
      testID={props.testID}
      disabled={props.disabled}
      selected={props.selected}
      focusable={props.focusable}
      accessibilityLabel={props.label}
      tooltip={props.tooltip}
      onPress={props.onPress}
      onPressDown={props.onPressDown}
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => hovered.set(false)}
      class={`group w-full flex-row items-center gap-2 rounded-(--radius-row) pl-2 transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3 selected:bg-surface-3 ${focusRing} disabled:opacity-40`}
      classList={{
        "h-7": !isNarrow() && !props.description,
        "h-11": isNarrow() && !props.description,
        "min-h-11 py-1.5": !!props.description,
        "pl-8": props.indent === true,
        "pr-2": !showActions(),
        "pr-1": showActions(),
      }}
    >
      <If when={props.icon}>
        {(name) => <Icon name={hovered() && props.hoverIcon ? props.hoverIcon : name()} tone="3" hoverTone="1" />}
      </If>
      <If when={hovered() && !isNarrow() ? props.disclosure : undefined} else={props.leading}>
        {(disclosure) => (
          <BaseButton
            testID={disclosure().testID}
            accessibilityLabel={disclosure().label}
            onPress={disclosure().onToggle}
            class={`size-4 shrink-0 items-center justify-center rounded-[4px] ${focusRing}`}
          >
            <Chevron open={disclosure().open} tone="3" hoverTone="1" />
          </BaseButton>
        )}
      </If>
      <If when={props.description} else={
        <Txt grow lines={1} fade tone={props.tone ?? "2"} hoverTone="1">{props.label}</Txt>
      }>
        <View class="min-w-0 flex-1">
          <View class="min-w-0 flex-row items-baseline gap-1.5">
            <Txt grow lines={1} fade tone={props.tone ?? "2"} hoverTone="1">{props.label}</Txt>
          </View>
          {props.description}
        </View>
      </If>
      {props.accessory}
      <If when={showActions()}>
        <View class="shrink-0 flex-row items-center">{props.actions}</View>
      </If>
      <If when={props.trailing && !showActions()}>
        <View class="shrink-0 flex-row items-center gap-2">{props.trailing}</View>
      </If>
      <If when={props.hint && hovered() && !isNarrow()}>
        <View class="shrink-0 flex-row items-center">{props.hint}</View>
      </If>
    </BaseButton>
  );
}
