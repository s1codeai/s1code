import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import type { AgentSettingsView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { RowEnd } from "../../../ui/Setting";
import { IconButton } from "../../../ui/IconButton";
import { TextField } from "../../../ui/TextField";
import { report } from "../../../shared/feedback";

type Variables = AgentSettingsView["env"];

export function EnvironmentEditor(props: { values: Variables; disabled?: boolean; save: (values: Variables) => void }) {
  const adding = signal(false);
  const key = signal("");
  const value = signal("");
  const valid = (name: string) => /^[A-Za-z_][A-Za-z0-9_]{0,127}$/.test(name) && !props.values.some((pair) => pair.key === name);
  const add = () => {
    const name = key().trim();
    if (!valid(name)) {
      report({ ok: false }, () => t("settings.agent.envKeyInvalid"));
      return;
    }
    props.save([...props.values, { key: name, value: value() }]);
    adding.set(false);
    key.set("");
    value.set("");
  };
  const replace = (name: string, change: Partial<Variables[number]>) => {
    if (change.key !== undefined && change.key !== name && !valid(change.key)) {
      report({ ok: false }, () => t("settings.agent.envKeyInvalid"));
      return;
    }
    props.save(props.values.map((pair) => pair.key === name ? { ...pair, ...change } : pair));
  };
  return (
    <View class="gap-2">
      <Each of={props.values} key={(pair) => pair.key}>
        {(pair) => (
          <View class="flex-row items-center gap-1.5">
            <TextField mono width="small" disabled={props.disabled} label={t("settings.agent.envKey")} placeholder={t("settings.agent.envKeyPlaceholder")} value={pair().key}
              onCommit={(name) => replace(pair().key, { key: name.trim() })} />
            <TextField mono width="full" disabled={props.disabled} label={t("settings.agent.envValue")} placeholder={t("settings.agent.envValuePlaceholder")} value={pair().value}
              onCommit={(next) => replace(pair().key, { value: next })} />
            <RowEnd>
              <IconButton icon="close" label={t("settings.agent.removeVar")} disabled={props.disabled} onPress={() => props.save(props.values.filter(({ key }) => key !== pair().key))} />
            </RowEnd>
          </View>
        )}
      </Each>
      <If when={adding()}>
        <View class="flex-row items-center gap-1.5">
          <TextField mono width="small" label={t("settings.agent.envKey")} placeholder={t("settings.agent.envKeyPlaceholder")} value={key()} onEdit={key.set} />
          <TextField mono width="full" label={t("settings.agent.envValue")} placeholder={t("settings.agent.envValuePlaceholder")} value={value()} onEdit={value.set} />
          <RowEnd>
            <IconButton icon="plus" label={t("settings.agent.addVar")} disabled={!key().trim()} onPress={add} />
            <IconButton icon="close" label={t("common.cancel")} onPress={() => adding.set(false)} />
          </RowEnd>
        </View>
      </If>
      <If when={!adding()}>
        <View class="flex-row">
          <Button variant="outline" icon="plus" label={t("settings.agent.addVar")} disabled={props.disabled} onPress={() => adding.set(true)} />
        </View>
      </If>
    </View>
  );
}
