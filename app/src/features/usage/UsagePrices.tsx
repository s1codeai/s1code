import { batch, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { report } from "../../shared/feedback";
import { environmentName } from "../../shared/names";
import { hasPermission, settingsIn } from "../../store/session";
import { updateSettingsIn } from "../../store/settings";
import type { EnvironmentView, SettingsView } from "../../store/types";
import { Button } from "../../ui/Button";
import { HeadEnd, RowEnd, SettingBlock, SettingGroup, SettingRow } from "../../ui/Setting";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { errorStatus, StatusLine } from "../../ui/Status";

type Price = SettingsView["usagePriceOverrides"][number];
const fields = ["input", "output", "cache_read", "cache_write"] as const;
type Rate = typeof fields[number];
type Draft = { model: string; locked: boolean } & Record<Rate, string>;

const fieldLabels: Record<Rate, () => string> = {
  input: () => t("usage.price.input"),
  output: () => t("usage.price.output"),
  cache_read: () => t("usage.price.read"),
  cache_write: () => t("usage.price.write"),
};

function priceDraft(price?: Price): Draft {
  return {
    model: price?.model ?? "",
    locked: price !== undefined,
    input: String(price?.input ?? ""),
    output: String(price?.output ?? ""),
    cache_read: String(price?.cacheRead ?? ""),
    cache_write: String(price?.cacheWrite ?? ""),
  };
}

function nanos(value: string): number | null {
  const raw = value.trim().replace(",", ".");
  if (!/^(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$/i.test(raw)) return null;
  const result = Math.round(Number(raw) * 1e9);
  if (!Number.isSafeInteger(result) || (result === 0 && /[1-9]/.test(raw.split(/e/i)[0] ?? ""))) return null;
  return result;
}

function parse(draft: Draft) {
  const model = draft.model.trim();
  const input = nanos(draft.input);
  const output = nanos(draft.output);
  const cache_read = nanos(draft.cache_read);
  const cache_write = nanos(draft.cache_write);
  if (!model || input === null || output === null
    || (draft.cache_read.trim() && cache_read === null)
    || (draft.cache_write.trim() && cache_write === null)) return null;
  return { model, price: { input, output, cache_read, cache_write } };
}

function PriceRows(props: { envId: string; edit?: (price: Price) => void; disabled?: boolean }) {
  return (
    <Each of={settingsIn(props.envId).usagePriceOverrides} key={(price) => price.model}>
      {(price) => (
        <SettingRow title={price().model} description={t("usage.price.rates", { input: price().input, output: price().output })}>
          <If when={props.edit}>
            {(edit) => <RowEnd><Button label={t("usage.price.edit")} testID="usage-price-edit" disabled={props.disabled} onPress={() => edit()(price())} /></RowEnd>}
          </If>
        </SettingRow>
      )}
    </Each>
  );
}

export function UsagePrices(props: { machines: EnvironmentView[] }) {
  return (
    <If when={props.machines.length === 1} else={
      <SettingGroup raised label={t("usage.group.prices")} testID="usage-prices">
        <SettingBlock><Txt size="small" tone="3">{t("usage.price.pickMachine")}</Txt></SettingBlock>
        <Each of={props.machines.filter((env) => settingsIn(env.envId).usagePriceOverrides.length > 0)} key={(env) => env.envId}>
          {(env) => (
            <>
              <SettingBlock><Txt size="small" weight="medium">{environmentName(env())}</Txt></SettingBlock>
              <PriceRows envId={env().envId} />
            </>
          )}
        </Each>
      </SettingGroup>
    }>
      <Each of={props.machines} key={(env) => env.envId}>
        {(env) => <UsagePriceEditor machine={env()} />}
      </Each>
    </If>
  );
}

function UsagePriceEditor(props: { machine: EnvironmentView }) {
  const draft = signal<Draft | null>(null);
  const error = signal(false);
  function edit(price?: Price) {
    error.set(false);
    draft.set(priceDraft(price));
  }
  const savePrice = async (form: Draft, model: string, price: Record<Rate, number | null> | null) => {
    draft.set(null);
    const result = await updateSettingsIn(props.machine.envId, { usage_price_overrides: { [model]: price } });
    if (result.ok) return;
    if (draft()) return report(result, () => t("usage.price.failed"), null);
    batch(() => {
      draft.set(form);
      error.set(true);
    });
  };
  const locked = () => !hasPermission(props.machine.envId, "settingsWrite");
  function save() {
    const current = draft();
    const parsed = current && parse(current);
    if (current && parsed) void savePrice(current, parsed.model, parsed.price);
  }
  return (
    <SettingGroup
      raised
      label={t("usage.group.prices")}
      testID="usage-prices"
      trailing={<HeadEnd height={24}><Button label={t("usage.price.add")} icon="plus" testID="usage-price-add" disabled={draft() !== null || locked()} onPress={() => edit()} /></HeadEnd>}
    >
      <SettingBlock>
        <Txt size="small" tone="3">{t("usage.price.hint")}</Txt>
      </SettingBlock>
      <PriceRows envId={props.machine.envId} edit={edit} disabled={locked()} />
      <If when={draft()}>
        {(form) => (
          <SettingBlock testID="usage-price-editor">
            <View class="gap-3">
              <View class="gap-1">
                <Txt size="small" tone="2">{t("usage.price.model")}</Txt>
                <View class="flex-row">
                  <TextField
                    width="full"
                    label={t("usage.price.model")}
                    placeholder={t("usage.price.modelPlaceholder")}
                    value={form().model}
                    disabled={form().locked || locked()}
                    testID="usage-price-model"
                    onEdit={(model) => draft.set({ ...form(), model })}
                  />
                </View>
              </View>
              <Each of={[fields.slice(0, 2), fields.slice(2)]} key={(row) => row[0]}>
                {(row) => (
                  <View class="flex-row gap-3">
                    <Each of={row()} key={(field) => field}>
                      {(field) => (
                        <View class="min-w-0 flex-1 gap-1">
                          <Txt size="small" tone="2">{fieldLabels[field()]()}</Txt>
                          <View class="flex-row">
                            <TextField
                              width="full"
                              label={fieldLabels[field()]()}
                              placeholder={field() === "input" || field() === "output" ? "0.00" : t("usage.price.useInput")}
                              value={form()[field()]}
                              disabled={locked()}
                              testID={`usage-price-${field()}`}
                              onEdit={(value) => draft.set({ ...form(), [field()]: value })}
                            />
                          </View>
                        </View>
                      )}
                    </Each>
                  </View>
                )}
              </Each>
              <View class="flex-row flex-wrap items-center justify-end gap-1.5">
                <View class="min-w-0 flex-1">
                  <StatusLine status={errorStatus(error() ? t("usage.price.failed") : null)} />
                </View>
                <If when={form().locked}>
                  <Button label={t("usage.price.remove")} testID="usage-price-remove" disabled={locked()} onPress={() => void savePrice(form(), form().model, null)} />
                </If>
                <Button label={t("usage.price.cancel")} onPress={() => draft.set(null)} />
                <Button label={t("usage.price.save")} variant="solid" testID="usage-price-save" disabled={locked() || parse(form()) === null} onPress={save} />
              </View>
            </View>
          </SettingBlock>
        )}
      </If>
    </SettingGroup>
  );
}
