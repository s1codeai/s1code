import { t } from "nsh/i18n";
import { scopedSettings, settingsWritable, settingsTarget } from "../../environments/target";
import { saveGitFetchInterval } from "../../../store/settings";
import { persist, report } from "../../../shared/feedback";
import { Button } from "../../../ui/Button";
import { SettingGroup } from "../../../ui/Setting";
import { TextField } from "../../../ui/TextField";
import { failureSlot } from "../../../ui/failure";
import { errorStatus } from "../../../ui/Status";
import { Txt } from "../../../ui/Txt";
import { Row, settingText } from "../rows";

export const gitFetchIntervalEntry = settingText("settings.gitFetchInterval", {
  aliases: ["settings.backgroundActivity"],
  keywords: ["Git", "fetch"],
});

export function GitFetchInterval() {
  const refused = failureSlot();
  const save = (value: string) => {
    const seconds = Number(value.trim());
    if (!value.trim() || !Number.isInteger(seconds) || seconds < 0 || seconds > 4_294_967_295) {
      report({ ok: false }, () => t("failure.invalidSetting"));
      return;
    }
    persist(saveGitFetchInterval(settingsTarget(), seconds));
  };
  return (
    <SettingGroup label={t("settings.backgroundActivity")}>
      <Row entry={gitFetchIntervalEntry} description={t("settings.gitFetchHint")} status={errorStatus(refused.text())}>
        <TextField
          testID="setting-git-fetch-interval"
          label={t("settings.gitFetchSeconds")}
          value={String(scopedSettings().automaticGitFetchSeconds)}
          placeholder=""
          width="small"
          disabled={!settingsWritable()}
          failure={refused}
          onCommit={save}
        />
        <Txt size="small" tone="3">{t("settings.gitFetchUnit")}</Txt>
        <If when={scopedSettings().automaticGitFetchSeconds > 0} else={
          <Txt size="small" tone="3" testID="git-fetch-off">{t("settings.autoPullOff")}</Txt>
        }>
          <Button variant="outline" label={t("settings.gitFetchTurnOff")} accessibilityLabel={t("settings.gitFetchDisable")}
            disabled={!settingsWritable()} onPress={() => persist(saveGitFetchInterval(settingsTarget(), 0))} />
        </If>
      </Row>
    </SettingGroup>
  );
}
