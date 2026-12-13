import { View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { desktopText, translate } from "../../i18n/locale";
import { persist, reveal } from "../../shared/feedback";
import type { ActionResult } from "../../store/types";
import { IconButton } from "../../ui/IconButton";
import { Select, type SelectOption } from "../../ui/Select";
import { SettingRow, type SettingRowProps } from "../../ui/Setting";
import type { Status } from "../../ui/Status";
import { Switch } from "../../ui/Switch";
import { Txt } from "../../ui/Txt";
import { focusOnRequest, targetRow } from "./navigation";
import { CopyIconButton } from "../../shared/CopyButton";

export type SettingsLocale = "en" | "zh-CN";

export type SettingEntry = {
  id: string;
  label: (locale?: SettingsLocale) => string;
  context?: string;
  terms: (locale: SettingsLocale) => string[];
  projectScoped?: boolean;
  open?: () => void;
};

export function settingText(
  key: string,
  options: { scope?: string; context?: string; label?: string; args?: Record<string, string>; aliases?: string[]; keywords?: string[]; projectScoped?: boolean; open?: () => void } = {},
): SettingEntry {
  return {
    id: options.scope ? `${key}-${options.scope}` : key,
    label: (locale) => options.label ?? translate(key, locale ? { ...options.args, locale } : options.args),
    context: options.context,
    projectScoped: options.projectScoped,
    open: options.open,
    terms: (locale) => [translate(key, { ...options.args, locale }), ...(options.aliases ?? []).map((alias) => translate(alias, { locale })), ...(options.keywords ?? [])],
  };
}

type Saving = Promise<ActionResult | void>;

type RowReset = { visible: boolean; disabled?: boolean; save: () => Saving };

export function Row(props: Omit<SettingRowProps, "title" | "rowRef" | "focusable"> & {
  entry: SettingEntry;
  title?: string;
  effect?: string;
  reset?: RowReset;
}) {
  const ref = focusOnRequest(() => props.entry.id, targetRow);
  const id = () => `settings-row-${props.entry.id}`;
  const resetLabel = () => t("settings.resetNamed", { setting: props.entry.label() });
  let view: ViewRef | undefined;
  return (
    <SettingRow
      {...props}
      testID={props.testID ?? id()}
      title={props.title ?? props.entry.label()}
      rowRef={(next) => {
        view = next;
        ref(next);
      }}
      focusable={targetRow() === props.entry.id || props.reset !== undefined}
      description={props.effect ?? props.description}
    >
      {props.children || props.reset?.visible ? (
        <>
          {props.children}
          <If when={props.reset?.visible ? props.reset : undefined}>
            {(reset) => (
              <IconButton
                icon="refresh"
                size={26}
                iconSize={14}
                label={resetLabel()}
                tip={{ placement: "top" }}
                testID={`${id()}-reset`}
                disabled={reset().disabled}
                onPress={() => {
                  view?.focus();
                  persist(reset().save());
                }}
              />
            )}
          </If>
        </>
      ) : undefined}
    </SettingRow>
  );
}

type ControlRow = { entry: SettingEntry; label?: string; description?: string; status?: Status | null; effect?: string; reset?: RowReset; disabled?: boolean };

export function SwitchRow(props: ControlRow & { testID: string; checked: boolean; save: (checked: boolean) => Saving }) {
  return (
    <Row entry={props.entry} description={props.description} status={props.status} effect={props.effect} reset={props.reset}>
      <Switch
        testID={props.testID}
        label={props.label ?? props.entry.label()}
        checked={props.checked}
        disabled={props.disabled}
        onChange={(checked) => persist(props.save(checked))}
      />
    </Row>
  );
}

export function inheritedOption<V extends string>(value: V, inherited: string): SelectOption<V> {
  return { value, label: t("settings.scope.useDefault"), detail: inherited, short: t("settings.scope.defaultValue", { value: inherited }) };
}

export function SelectRow<V extends string>(props: ControlRow & { testID: string; value: V; options: SelectOption<V>[]; save: (value: V) => Saving }) {
  return (
    <Row entry={props.entry} description={props.description} status={props.status} effect={props.effect} reset={props.reset}>
      <Select
        testID={props.testID}
        disabled={props.disabled}
        label={props.label ?? props.entry.label()}
        value={props.value}
        options={props.options}
        onChange={(value) => persist(props.save(value))}
      />
    </Row>
  );
}

export function Target(props: { entry: SettingEntry; shrink?: boolean; children: JSX.Element }) {
  const ref = focusOnRequest(() => props.entry.id, targetRow);
  return (
    <View
      testID={`settings-row-${props.entry.id}`}
      ref={ref}
      focusable={targetRow() === props.entry.id}
      accessibilityLabel={props.entry.label()}
      class="focus:ring-2 focus:ring-focus"
      classList={{ "min-w-0 shrink rounded-full": props.shrink === true }}
    >
      {props.children}
    </View>
  );
}

export function PathRow(props: { entry: SettingEntry; path: string; display?: string; testID?: string; reveal?: boolean }) {
  return (
    <Row dense entry={props.entry} testID={props.testID}>
      <View class="max-w-[340px] shrink">
        <Txt size="code" tone="3" shrink lines={1} middle>{props.display ?? props.path}</Txt>
      </View>
      <CopyIconButton size={26} iconSize={14} label={t("settings.env.copy")} tip={{ placement: "top" }} text={() => props.path} />
      <If when={props.reveal !== false}>
        <IconButton icon="external" size={26} iconSize={14} label={desktopText("settings.env.reveal")} tip={{ placement: "top" }} onPress={() => reveal(props.path)} />
      </If>
    </Row>
  );
}
