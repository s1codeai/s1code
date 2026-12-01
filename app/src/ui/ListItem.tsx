import { signal, View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { Txt } from "./Txt";

export type ListItemProps = {
  label: string;
  icon?: IconName;
  hoverIcon?: IconName;
  leading?: JSX.Element;
  trailing?: JSX.Element;
  actions?: JSX.Element;
  tooltip?: JSX.Element;
  tone?: "1" | "2" | "3";
  hint?: JSX.Element;
  tall?: boolean;
  indent?: boolean;
  selected?: boolean;
  disabled?: boolean;
  testID?: string;
  editor?: JSX.Element;
  onPress?: () => void;
};

function EditingRow(props: ListItemProps & { editor: JSX.Element }) {
  return (
    <View
      testID={props.testID}
      class="w-full flex-row items-center gap-[7px] rounded-(--radius-row) bg-surface-3 pl-[9px] pr-2"
      classList={{
        "h-[30px]": !isNarrow() && props.tall === true,
        "h-7": !isNarrow() && props.tall !== true,
        "h-11": isNarrow(),
        "pl-[30px]": props.indent === true,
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
  const showActions = () => props.actions !== undefined && (hovered() || isNarrow());
  return (
    <BaseButton
      testID={props.testID}
      disabled={props.disabled}
      selected={props.selected}
      accessibilityLabel={props.label}
      tooltip={props.tooltip}
      onPress={props.onPress}
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => hovered.set(false)}
      class="group w-full flex-row items-center gap-[7px] rounded-(--radius-row) pl-[9px] transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3 selected:bg-surface-3 focus-visible:ring-2 focus-visible:ring-focus disabled:opacity-40"
      classList={{
        "h-[30px]": !isNarrow() && props.tall === true,
        "h-7": !isNarrow() && props.tall !== true,
        "h-11": isNarrow(),
        "pl-[30px]": props.indent === true,
        "pr-2": !showActions(),
        "pr-[2px]": showActions(),
      }}
    >
      <If when={props.icon}>
        {(name) => <Icon name={hovered() && props.hoverIcon ? props.hoverIcon : name()} tone="3" hoverTone="1" />}
      </If>
      {props.leading}
      <Txt grow lines={1} fade tone={props.tone ?? "2"} hoverTone="1">
        {props.label}
      </Txt>
      <If when={showActions()}>
        <View class="shrink-0 flex-row items-center">{props.actions}</View>
      </If>
      <If when={props.trailing && !showActions()}>
        <View class="shrink-0 flex-row items-center gap-1.5">{props.trailing}</View>
      </If>
      <If when={props.hint && hovered() && !isNarrow()}>
        <View class="shrink-0 flex-row items-center">{props.hint}</View>
      </If>
    </BaseButton>
  );
}
