import { signal, View, type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { isWide } from "./layout";
import { StatusLine, type Status } from "./Status";
import type { RowHeight } from "./control";
import { ControlRow } from "./ControlRow";
import { PopoverAnchor } from "./Popover";
import { classes, focusRing, panel, settingCell, softCard, targetFocus } from "./styles";
import { Txt } from "./Txt";

export function SettingsHeader(props: { title?: string; description?: string; lead?: JSX.Element; editor?: JSX.Element; titleTrailing?: JSX.Element; trailing?: JSX.Element }) {
  return (
    <View class="flex-row flex-wrap items-start gap-x-3 gap-y-2">
      <View class="flex-1" classList={{ "min-w-45": !!(props.title || props.editor || props.titleTrailing || props.description) }}>
        <If when={props.title || props.editor || props.titleTrailing}>
          <View class="h-7 min-w-0 flex-row items-center gap-2">
            {props.lead}
            <If when={props.editor} else={
              <If when={props.title}>
                {(title) => <Txt size="heading" weight="medium" shrink lines={1}>{title()}</Txt>}
              </If>
            }>
              {(editor) => editor()}
            </If>
            {props.titleTrailing}
          </View>
        </If>
        <If when={props.description}>{(text) => <Txt tone="3" lines={isWide() ? 1 : undefined}>{text()}</Txt>}</If>
      </View>
      <If when={props.trailing}>
        <ControlRow height={28} spacing="buttons" class="min-h-7">{props.trailing}</ControlRow>
      </If>
    </View>
  );
}

export function SettingGroup(props: { raised?: boolean; flat?: boolean; label?: string; trailing?: JSX.Element; testID?: string; children: JSX.Element }) {
  return (
    <View testID={props.testID} class="w-full">
      <If when={props.label || props.trailing} else={<View class="h-5" />}>
        <View class="min-h-7 flex-row items-end gap-2" classList={{ "pt-6 pb-2": !props.raised && !props.flat, "pt-6 pb-0.5": props.flat, "pt-5 pb-2.5": props.raised }}>
          <Txt size={props.raised ? "ui" : "small"} tone={props.raised ? "1" : "3"} weight={props.raised ? "medium" : "normal"} grow lines={1}>{props.label ?? ""}</Txt>
          <If when={props.trailing}>
            <ControlRow height={24} spacing="buttons" class="h-6 -my-0.75">{props.trailing}</ControlRow>
          </If>
        </View>
      </If>
      <If when={props.flat} else={<SettingCard raised={props.raised}>{props.children}</SettingCard>}>{props.children}</If>
    </View>
  );
}

export function SettingRows(props: { children: JSX.Element }) {
  return <View class="overflow-hidden"><View class="-mt-px">{props.children}</View></View>;
}

export function SettingCard(props: { raised?: boolean; children: JSX.Element; testID?: string }) {
  return (
    <View testID={props.testID} class={`w-full overflow-hidden ${props.raised ? panel : softCard}`}>
      <SettingRows>{props.children}</SettingRows>
    </View>
  );
}

export type SettingRowProps = {
  title: string;
  description?: string;
  status?: Status | null;
  detail?: JSX.Element;
  leading?: JSX.Element;
  nested?: boolean;
  top?: boolean;
  dense?: boolean;
  reserve?: boolean;
  selected?: boolean;
  editor?: JSX.Element;
  body?: JSX.Element;
  rowRef?: (view: ViewRef) => void;
  focusable?: boolean;
  onBlur?: () => void;
  testID?: string;
  disabled?: boolean;
  expanded?: boolean;
  onPress?: () => void;
  children?: JSX.Element;
};

export function SettingRow(props: SettingRowProps) {
  const controls = signal<ViewRef | null>(null);
  const content = () => (
    <>
      <View
        class="flex-row gap-4"
        classList={{
          "items-center": props.top !== true && isWide(),
          "items-start": props.top === true,
          "flex-wrap items-center gap-y-2": !isWide() && props.top !== true,
          "min-h-11 py-2.5": props.dense !== true,
          "min-h-10 py-2": props.dense === true,
        }}
      >
        <If when={props.leading}>
          <View class="-mr-1 min-w-5 shrink-0 items-center" classList={{ "ml-8": props.nested === true }}>{props.leading}</View>
        </If>
        <View class="min-w-0 flex-1 gap-0.5" classList={{ "min-w-40": !isWide() }}>
          <If when={props.editor} else={<Txt lines={isWide() ? 1 : undefined}>{props.title}</Txt>}>
            {(editor) => editor()}
          </If>
          <StatusLine status={props.status} hint={props.description} multiline={!isWide()} />
          {props.detail}
        </View>
        <If when={props.children}>
          <PopoverAnchor.Provider value={controls}>
            <ControlRow ref={controls.set} height={28} spacing="buttons" class={isWide() ? undefined : classes("ml-auto", props.reserve && "min-w-67 justify-end")}>{props.children}</ControlRow>
          </PopoverAnchor.Provider>
        </If>
      </View>
      <If when={props.body}>
        <View class="pb-2.5">{props.body}</View>
      </If>
    </>
  );
  return (
    <If when={props.onPress} else={
      <View
        testID={props.testID}
        ref={props.rowRef}
        focusable={props.focusable}
        onBlur={props.onBlur}
        accessibilityLabel={props.focusable ? props.title : undefined}
        class={`${settingCell} ${targetFocus}`}
      >
        {content()}
      </View>
    }>
      {(press) => (
        <BaseButton
          testID={props.testID}
          ref={props.rowRef}
          disabled={props.disabled}
          expanded={props.expanded}
          selected={props.selected}
          accessibilityLabel={props.title}
          onPress={press()}
          class={`group w-full hover:bg-surface-2 selected:bg-surface-2 disabled:opacity-40 ${focusRing}`}
        >
          <View class={settingCell}>{content()}</View>
        </BaseButton>
      )}
    </If>
  );
}

export function RowEnd(props: { children: JSX.Element }) {
  return <ControlRow height={28} place="optionEnd">{props.children}</ControlRow>;
}

export function HeadEnd(props: { height?: RowHeight; children: JSX.Element }) {
  return <ControlRow height={props.height ?? 28} place="headEnd">{props.children}</ControlRow>;
}

export function AddRow(props: { label: string; icon?: IconName; testID?: string; disabled?: boolean; onPress?: () => void }) {
  return (
    <BaseButton
      testID={props.testID}
      disabled={props.disabled}
      accessibilityLabel={props.label}
      onPress={props.onPress}
      class={`group w-full hover:bg-surface-2 selected:bg-surface-2 disabled:opacity-40 ${focusRing}`}
    >
      <View class={`min-h-11 flex-row items-center gap-3 ${settingCell}`}>
        <View class="min-w-5 shrink-0 items-center"><Icon name={props.icon ?? "plus"} size={16} tone="3" hoverTone="1" /></View>
        <Txt lines={1} shrink>{props.label}</Txt>
      </View>
    </BaseButton>
  );
}

export function RowArrow() {
  return <Icon name="chevron-right" size={16} tone="4" />;
}

export function SettingBlock(props: { children: JSX.Element; label?: string; testID?: string }) {
  return (
    <View testID={props.testID} accessibilityLabel={props.label} class={`py-2.5 ${settingCell}`}>
      {props.children}
    </View>
  );
}

export function SettingHeroRow(props: {
  title: string;
  titleTrailing?: JSX.Element;
  description: string;
  status?: Status | null;
  leading: JSX.Element;
  testID?: string;
  children?: JSX.Element;
}) {
  return (
    <View testID={props.testID} class={`flex-row flex-wrap items-center gap-3 py-3.5 ${settingCell}`}>
      {props.leading}
      <View class="min-w-40 flex-1 gap-0.5">
        <View class="min-w-0 flex-row items-center gap-2">
          <Txt weight="medium" lines={1} shrink>{props.title}</Txt>
          {props.titleTrailing}
        </View>
        <StatusLine status={props.status} hint={props.description} multiline={!isWide()} />
      </View>
      <If when={props.children}>
        <ControlRow height={28} spacing="buttons" class="ml-auto">{props.children}</ControlRow>
      </If>
    </View>
  );
}
