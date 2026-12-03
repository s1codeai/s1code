import { type JSX } from "nsh";
import { Tab as BaseTab, Tabs as BaseTabs } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { Txt } from "./Txt";

export function Tabs(props: { label: string; children: JSX.Element; testID?: string }) {
  return (
    <BaseTabs testID={props.testID} accessibilityLabel={props.label} orientation="horizontal" class="shrink-0 flex-row items-center gap-0.5">
      {props.children}
    </BaseTabs>
  );
}

export type TabProps = {
  label: string;
  icon?: IconName;
  selected: boolean;
  disabled?: boolean;
  testID?: string;
  onPress: () => void;
};

export function Tab(props: TabProps) {
  return (
    <BaseTab
      testID={props.testID}
      selected={props.selected}
      disabled={props.disabled}
      accessibilityLabel={props.label}
      onPress={props.onPress}
      class="group shrink-0 flex-row items-center gap-1.5 rounded-lg border border-transparent px-2.5 transition-colors duration-100 hover:bg-surface-1 selected:border-line-1 selected:bg-surface-2 focus-visible:ring-2 focus-visible:ring-focus disabled:opacity-40"
      classList={{ "h-[30px]": !isNarrow(), "h-11": isNarrow() }}
    >
      <If when={props.icon}>{(name) => <Icon name={name()} size={14} tone="3" hoverTone="1" />}</If>
      <Txt tone="3" hoverTone="1">
        {props.label}
      </Txt>
    </BaseTab>
  );
}
