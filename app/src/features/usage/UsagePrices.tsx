import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { settings } from "../../store/session";
import { updateSettings } from "../../store/settings";
import { Button } from "../../ui/Button";
import { SettingBlock, SettingGroup, SettingRow } from "../../ui/Setting";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";

type Price = ReturnType<typeof settings>["usagePriceOverrides"][number];
const fields = ["input", "output", "cache_read", "cache_write"] as const;
type Rate = typeof fields[number];
type Draft = { model: string; locked: boolean } & Record<Rate, string>;

function fieldLabel(field: Rate) {
  switch (field) {
    case "input": return t("usage.price.input");
    case "output": return t("usage.price.output");
    case "cache_read": return t("usage.price.read");
    case "cache_write": return t("usage.price.write");
  }
}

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

export function UsagePrices() {
  const draft = signal<Draft | null>(null);
  const busy = signal(false);
  const error = signal(false);
  function edit(price?: Price) {
    error.set(false);
    draft.set(priceDraft(price));
  }
  async function persist(model: string, price: Record<Rate, number | null> | null) {
    if (busy()) return;
    busy.set(true);
    error.set(false);
    try {
      const result = await updateSettings({ usage_price_overrides: { [model]: price } });
      if (!result.ok) error.set(true);
      else draft.set(null);
    } catch {
      error.set(true);
    } finally {
      busy.set(false);
    }
  }
  function save() {
    const current = draft();
    const parsed = current && parse(current);
    if (parsed) void persist(parsed.model, parsed.price);
  }
  return (
    <SettingGroup
      label={t("usage.group.prices")}
      testID="usage-prices"
      trailing={<Button label={t("usage.price.add")} icon="plus" testID="usage-price-add" disabled={draft() !== null || busy()} onPress={() => edit()} />}
    >
      <SettingBlock>
        <Txt size="small" tone="3">{t("usage.price.hint")}</Txt>
      </SettingBlock>
      <Each of={settings().usagePriceOverrides} key={(price) => price.model}>
        {(price) => (
          <SettingRow title={price().model} clamp description={t("usage.price.rates", { input: price().input, output: price().output })}>
            <Button label={t("usage.price.edit")} testID="usage-price-edit" disabled={busy()} onPress={() => edit(price())} />
          </SettingRow>
        )}
      </Each>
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
                    disabled={form().locked || busy()}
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
                          <Txt size="small" tone="2">{fieldLabel(field())}</Txt>
                          <View class="flex-row">
                            <TextField
                              width="full"
                              label={fieldLabel(field())}
                              placeholder={field() === "input" || field() === "output" ? "0.00" : t("usage.price.useInput")}
                              value={form()[field()]}
                              disabled={busy()}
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
              <View class="flex-row flex-wrap justify-end gap-1.5">
                <If when={form().locked}>
                  <Button label={t("usage.price.remove")} testID="usage-price-remove" disabled={busy()} onPress={() => void persist(form().model, null)} />
                </If>
                <Button label={t("usage.price.cancel")} disabled={busy()} onPress={() => draft.set(null)} />
                <Button label={t("usage.price.save")} variant="solid" testID="usage-price-save" disabled={busy() || parse(form()) === null} onPress={save} />
              </View>
              <If when={error()}>
                <Txt size="small" tone="destructive">{t("usage.price.failed")}</Txt>
              </If>
            </View>
          </SettingBlock>
        )}
      </If>
    </SettingGroup>
  );
}
