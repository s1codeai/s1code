import { View, type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { t } from "nsh/i18n";
import { isNarrow } from "./layout";
import { StatusLine, type Status } from "./Status";
import { panel } from "./styles";
import { Txt } from "./Txt";

export function TitleSeparator() {
  return <Txt tone="4">{t("settings.scope.separator")}</Txt>;
}

export function SettingsHeader(props: { title?: string; description?: string; titleTrailing?: JSX.Element; trailing?: JSX.Element }) {
  return (
    <View class="flex-row flex-wrap items-start gap-x-3 gap-y-2">
      <View class="flex-1" classList={{ "min-w-[180px]": !!(props.title || props.titleTrailing || props.description) }}>
        <If when={props.title || props.titleTrailing}>
          <View class="h-7 min-w-0 flex-row items-center gap-2">
            <If when={props.title}>
              {(title) => <Txt size="heading" weight="medium" lines={1}>{title()}</Txt>}
            </If>
            {props.titleTrailing}
          </View>
        </If>
        <If when={props.description}>{(text) => <Txt tone="3" lines={isNarrow() ? undefined : 1}>{text()}</Txt>}</If>
      </View>
      <If when={props.trailing}>
        <View class="min-h-7 shrink-0 flex-row items-center gap-1.5">{props.trailing}</View>
      </If>
    </View>
  );
}

export function SettingGroup(props: { raised?: boolean; label?: string; trailing?: JSX.Element; testID?: string; children: JSX.Element }) {
  return (
    <View testID={props.testID} class="w-full">
      <If when={props.label || props.trailing} else={<View class="h-5" />}>
        <View class="min-h-7 flex-row items-end gap-2" classList={{ "pt-6 pb-2": !props.raised, "pt-5 pb-2.5": props.raised }}>
          <Txt size={props.raised ? "ui" : "small"} tone={props.raised ? "1" : "3"} weight={props.raised ? "medium" : "normal"} grow lines={1}>{props.label ?? ""}</Txt>
          <If when={props.trailing}>
            <View class="-my-1 shrink-0 flex-row items-center gap-1.5">{props.trailing}</View>
          </If>
        </View>
      </If>
      <SettingCard raised={props.raised}>{props.children}</SettingCard>
    </View>
  );
}

export function SettingCard(props: { raised?: boolean; children: JSX.Element; testID?: string }) {
  const rows = () => <View class="-mt-px">{props.children}</View>;
  return (
    <View testID={props.testID} class={`w-full overflow-hidden ${props.raised ? panel : "rounded-(--radius-card) bg-surface-1"}`}>
      <If when={props.raised} else={rows()}><View class="overflow-hidden">{rows()}</View></If>
    </View>
  );
}

export type SettingRowProps = {
  title: string;
  description?: string;
  status?: Status | null;
  detail?: JSX.Element;
  leading?: JSX.Element;
  top?: boolean;
  dense?: boolean;
  editor?: JSX.Element;
  body?: JSX.Element;
  rowRef?: (view: ViewRef) => void;
  focusable?: boolean;
  testID?: string;
  disabled?: boolean;
  expanded?: boolean;
  onPress?: () => void;
  children?: JSX.Element;
};

export function SettingRow(props: SettingRowProps) {
  const content = () => (
    <>
      <View
        class="flex-row gap-4"
        classList={{
          "items-center": props.top !== true && !isNarrow(),
          "items-start": props.top === true,
          "flex-wrap items-center gap-y-2": isNarrow() && props.top !== true,
          "min-h-11 py-2.5": props.dense !== true,
          "min-h-10 py-2": props.dense === true,
        }}
      >
        {props.leading}
        <View class="min-w-0 flex-1 gap-0.5" classList={{ "min-w-[160px]": isNarrow() }}>
          <If when={props.editor} else={<Txt lines={isNarrow() ? undefined : 1}>{props.title}</Txt>}>
            {(editor) => editor()}
          </If>
          <StatusLine status={props.status} hint={props.description} multiline={isNarrow()} />
          {props.detail}
        </View>
        <If when={props.children}>
          <View class="shrink-0 flex-row items-center gap-1.5">{props.children}</View>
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
        accessibilityLabel={props.focusable ? props.title : undefined}
        class="mx-3 border-t border-line-1 focus:rounded-(--radius-row) focus:bg-surface-2 focus:ring-2 focus:ring-focus"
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
          accessibilityLabel={props.title}
          onPress={press()}
          class="group w-full hover:bg-surface-2 active:bg-surface-3 focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-focus disabled:opacity-40"
          classList={{ "cursor-pointer": props.disabled !== true }}
        >
          <View class="mx-3 border-t border-line-1">{content()}</View>
        </BaseButton>
      )}
    </If>
  );
}

export function SettingBlock(props: { children: JSX.Element; label?: string; testID?: string }) {
  return (
    <View testID={props.testID} accessibilityLabel={props.label} class="mx-3 border-t border-line-1 py-2.5">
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
    <View testID={props.testID} class="mx-3 flex-row flex-wrap items-center gap-3 border-t border-line-1 py-3.5">
      {props.leading}
      <View class="min-w-[160px] flex-1 gap-0.5">
        <View class="min-w-0 flex-row items-center gap-2">
          <Txt weight="medium" lines={1} shrink>{props.title}</Txt>
          {props.titleTrailing}
        </View>
        <StatusLine status={props.status} hint={props.description} multiline={isNarrow()} />
      </View>
      <If when={props.children}>
        <View class="ml-auto shrink-0 flex-row items-center gap-1.5">{props.children}</View>
      </If>
    </View>
  );
}
