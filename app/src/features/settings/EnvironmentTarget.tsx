import { t } from "nsh/i18n";
import { environmentName } from "../../shared/names";
import { environments } from "../../store/session";
import { Select } from "../../ui/Select";
import { setSettingsTarget, settingsTarget } from "../environments/target";

export function EnvironmentTarget(props: { testID: string }) {
  return (
    <If when={environments().length > 1}>
      <Select
        testID={props.testID}
        label={t("settings.target")}
        value={settingsTarget()}
        options={environments().map((env) => ({
          value: env.envId,
          label: environmentName(env),
          description: env.connection === "online" ? undefined : t("settings.targetOffline"),
        }))}
        onChange={setSettingsTarget}
      />
    </If>
  );
}
