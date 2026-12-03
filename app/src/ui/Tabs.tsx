import { type JSX } from "nsh";
import { Tab as BaseTab, Tabs as BaseTabs } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { Tip } from "./Tip";
import { Txt } from "./Txt";

export function Tabs(props: { label: string; children: JSX.Element; testID?: string }) {
  return (
    <BaseTabs testID={props.testID} accessibilityLabel={props.label} orientation="horizontal" class="min-w-0 flex-row items-center gap-0.5">
      {props.children}
    </BaseTabs>
  );
}

export type TabProps = {
  label: string;
  icon?: IconName;
  selected: boolean;
  compact?: boolean;
  disabled?: boolean;
  testID?: string;
  onPress: () => void;
};

export function Tab(props: TabProps) {
  const showLabel = () => !props.compact || props.selected;
  return (
    <BaseTab
      testID={props.testID}
      selected={props.selected}
      disabled={props.disabled}
      accessibilityLabel={props.label}
      tooltip={props.compact && !props.selected ? <Tip label={props.label} placement="bottom" /> : undefined}
      onPress={props.onPress}
      class="group min-w-0 shrink flex-row items-center gap-1.5 rounded-lg border border-transparent transition-colors duration-100 hover:bg-surface-1 focus-visible:ring-2 focus-visible:ring-focus disabled:opacity-40"
      classList={{
        "h-[30px]": !isNarrow(),
        "h-11": isNarrow(),
        "px-2": !showLabel(),
        "max-w-[180px] px-2.5": showLabel(),
        "border-line-1 bg-surface-2": props.selected,
      }}
    >
      <If when={props.icon}>
        {(name) => <Icon name={name()} size={14} tone={props.selected ? "1" : "3"} />}
      </If>
      <If when={showLabel()}>
        <Txt tone={props.selected ? "1" : "3"} lines={1} shrink>
          {props.label}
        </Txt>
      </If>
    </BaseTab>
  );
}
