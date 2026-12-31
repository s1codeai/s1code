import { computed, inputModality, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { translate } from "../../i18n/locale";
import type { SettingsSubpage } from "../../shared/dialogs";
import { persist } from "../../shared/feedback";
import type { ActionResult } from "../../store/types";
import { corner } from "../../ui/control";
import { IconButton } from "../../ui/IconButton";
import { Segmented, type SegmentedOption } from "../../ui/Segmented";
import { Select, type SelectOption } from "../../ui/Select";
import { RowArrow, RowEnd, SettingRow, type SettingRowProps } from "../../ui/Setting";
import type { Status } from "../../ui/Status";
import { Switch } from "../../ui/Switch";
import { focusOnRequest, lightRow, litRow, litTarget } from "./navigation";
import { targetFocus } from "../../ui/styles";
import { Txt } from "../../ui/Txt";

export type SettingsLocale = "en" | "zh-CN";

export type SettingEntry = {
  id: string;
  envId?: string;
  label: (locale?: SettingsLocale) => string;
  context?: string;
  terms: (locale: SettingsLocale) => string[];
  subpage?: SettingsSubpage;
  run?: () => void;
};

type SettingAlias = string | ((locale: SettingsLocale) => string);

export function settingText(
  key: string,
  options: { scope?: string; envId?: string; context?: string; label?: string; args?: Record<string, string>; aliases?: SettingAlias[]; keywords?: string[]; subpage?: SettingsSubpage; run?: () => void } = {},
): SettingEntry {
  return {
    id: options.scope ? `${key}-${options.scope}` : key,
    envId: options.envId,
    label: (locale) => options.label ?? translate(key, locale ? { ...options.args, locale } : options.args),
    context: options.context,
    subpage: options.subpage,
    run: options.run,
    terms: (locale) => [translate(key, { ...options.args, locale }), ...(options.aliases ?? []).map((alias) => typeof alias === "string" ? translate(alias, { locale }) : alias(locale)), ...(options.keywords ?? [])],
  };
}

type Saving = Promise<ActionResult | void>;

type RowReset = { visible: boolean; disabled?: boolean; save: () => Saving };

export function Row(props: Omit<SettingRowProps, "title" | "rowRef" | "focusable" | "onBlur"> & {
  entry: SettingEntry;
  title?: string;
  reset?: RowReset;
}) {
  const target = litTarget(() => props.entry.id);
  const id = () => `settings-row-${props.entry.id}`;
  const resetLabel = () => t("settings.resetNamed", { setting: props.entry.label() });
  const filled = computed(() => Boolean(props.children || props.reset?.visible));
  return (
    <SettingRow
      {...props}
      testID={props.testID ?? id()}
      title={props.title ?? props.entry.label()}
      rowRef={target.ref}
      focusable={litRow() === props.entry.id}
      onBlur={target.onBlur}
      description={props.description}
    >
      {filled() ? (
        <>
          {props.children}
          <If when={props.reset?.visible ? props.reset : undefined}>
            {(reset) => (
              <RowEnd>
                <IconButton
                  icon="refresh"
                  label={resetLabel()}
                  tip={{ placement: "top" }}
                  testID={`${id()}-reset`}
                  disabled={reset().disabled}
                  onPress={() => {
                    if (inputModality() === "keyboard") lightRow(props.entry.id);
                    persist(reset().save());
                  }}
                />
              </RowEnd>
            )}
          </If>
        </>
      ) : undefined}
    </SettingRow>
  );
}

type ControlRow = { entry: SettingEntry; title?: string; label?: string; description?: string; status?: Status | null; disabled?: boolean; busy?: boolean };

export function SwitchRow(props: ControlRow & { testID: string; checked: boolean; save: (checked: boolean) => Saving }) {
  return (
    <Row entry={props.entry} title={props.title} description={props.description} status={props.status}>
      <Switch
        testID={props.testID}
        label={props.label ?? props.entry.label()}
        checked={props.checked}
        disabled={props.disabled}
        busy={props.busy}
        onChange={(checked) => persist(props.save(checked))}
      />
    </Row>
  );
}

export function SelectRow<V extends string>(props: ControlRow & { testID: string; value: V; mixed?: boolean; options: SelectOption<V>[]; body?: JSX.Element; save: (value: V) => Saving }) {
  return (
    <Row entry={props.entry} title={props.title} description={props.description} status={props.status} body={props.body}>
      <Select
        testID={props.testID}
        disabled={props.disabled}
        busy={props.busy}
        label={props.label ?? props.entry.label()}
        value={props.value}
        mixed={props.mixed ? t("settings.mixed") : undefined}
        options={props.options}
        onChange={(value) => persist(props.save(value))}
      />
    </Row>
  );
}

const never = "never";
const afterDays = (days: number) => days === 0 ? t("settings.rightAway") : tn("settings.afterDays", days);

export function DaysRow(props: ControlRow & { testID: string; days: number[]; value: number | null | undefined; mixed?: boolean; save: (days: number | null) => Saving }) {
  const options = () => {
    const current = props.value;
    const choices = current == null || props.days.includes(current) ? props.days : [...props.days, current].sort((a, b) => a - b);
    return [{ value: never, label: t("settings.never") }, ...choices.map((days) => ({ value: String(days), label: afterDays(days) }))];
  };
  return (
    <SelectRow entry={props.entry} title={props.title} label={props.label} description={props.description} status={props.status} disabled={props.disabled}
      testID={props.testID} value={String(props.value ?? never)} mixed={props.mixed} options={options()} save={(value) => props.save(value === never ? null : Number(value))} />
  );
}

export function SegmentedRow<V extends string>(props: ControlRow & { testID: string; value: V; options: SegmentedOption<V>[]; body?: JSX.Element; save: (value: V) => Saving }) {
  return (
    <Row entry={props.entry} title={props.title} description={props.description} status={props.status} body={props.body}>
      <Segmented
        testID={props.testID}
        disabled={props.disabled}
        label={props.label ?? props.entry.label()}
        value={props.value}
        options={props.options.map((option) => ({ ...option, testID: option.testID ?? `${props.testID}-${option.value}` }))}
        onChange={(value) => {
          if (value !== props.value) persist(props.save(value));
        }}
      />
    </Row>
  );
}

export function Target(props: { entry: SettingEntry; testID?: string; class?: string; children: JSX.Element }) {
  const target = litTarget(() => props.entry.id);
  return (
    <View
      testID={props.testID ?? `settings-row-${props.entry.id}`}
      ref={target.ref}
      focusable={litRow() === props.entry.id}
      onBlur={target.onBlur}
      accessibilityLabel={props.entry.label()}
      class={`${props.class ?? "-mx-2 px-2"} ${corner.row} ${targetFocus}`}
    >
      {props.children}
    </View>
  );
}


export function LinkRow(props: { entry: SettingEntry; description?: string; detail?: string; status?: Status | null; leading?: JSX.Element; testID?: string; disabled?: boolean; onPress: () => void; children?: JSX.Element }) {
  const ref = focusOnRequest(() => props.entry.id, litRow);
  return (
    <SettingRow
      testID={props.testID ?? `settings-row-${props.entry.id}`}
      title={props.entry.label()}
      description={props.description}
      status={props.status}
      leading={props.leading}
      disabled={props.disabled}
      rowRef={ref}
      onPress={props.onPress}
    >
      {props.children}
      <If when={props.detail}>{(text) => <Txt size="small" tone="3" lines={1}>{text()}</Txt>}</If>
      <RowArrow />
    </SettingRow>
  );
}
