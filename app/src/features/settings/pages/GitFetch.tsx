import { t } from "nsh/i18n";
import { localOnline, settings } from "../../../store/session";
import { saveGitFetchInterval } from "../../../store/settings";
import { persist } from "../../../shared/feedback";
import { Button } from "../../../ui/Button";
import { SettingGroup } from "../../../ui/Setting";
import { TextField } from "../../../ui/TextField";
import { showToast } from "../../../ui/Toast";
import { Txt } from "../../../ui/Txt";
import { Row, settingText } from "../rows";

export const gitFetchIntervalEntry = settingText("settings.gitFetchInterval", {
  aliases: ["settings.backgroundActivity"],
  keywords: ["Git", "fetch"],
});

export function GitFetchInterval() {
  const save = (value: string) => {
    const seconds = Number(value.trim());
    if (!value.trim() || !Number.isInteger(seconds) || seconds < 0 || seconds > 4_294_967_295) {
      showToast(() => t("failure.invalidSetting"), { tone: "error" });
      return;
    }
    persist(saveGitFetchInterval(seconds));
  };
  return (
    <SettingGroup label={t("settings.backgroundActivity")}>
      <Row entry={gitFetchIntervalEntry} description={t("settings.gitFetchHint")}>
        <TextField
          testID="setting-git-fetch-interval"
          label={t("settings.gitFetchSeconds")}
          value={String(settings().automaticGitFetchSeconds)}
          placeholder=""
          width="small"
          disabled={!localOnline()}
          onCommit={save}
        />
        <Txt size="small" tone="3">{t("settings.gitFetchUnit")}</Txt>
        <If when={settings().automaticGitFetchSeconds > 0} else={
          <Txt size="small" tone="3" testID="git-fetch-off">{t("settings.autoPullOff")}</Txt>
        }>
          <Button variant="outline" label={t("settings.gitFetchTurnOff")} accessibilityLabel={t("settings.gitFetchDisable")}
            disabled={!localOnline()} onPress={() => persist(saveGitFetchInterval(0))} />
        </If>
      </Row>
    </SettingGroup>
  );
}
