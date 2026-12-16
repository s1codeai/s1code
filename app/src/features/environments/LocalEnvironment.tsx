import { platform, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../i18n/locale";
import { askConfirm } from "../../shared/confirm";
import { connectionDetail } from "../../shared/connection";
import { localEnvironment } from "../../store/session";
import { reportAsync } from "../../shared/feedback";
import { localEnvironmentEnabled, setLocalEnvironmentEnabled } from "../../store/environments";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { SettingGroup } from "../../ui/Setting";
import { Switch } from "../../ui/Switch";
import { Txt } from "../../ui/Txt";
import { currentDaemonInfo } from "../settings/daemon";
import { setSettingsOpen } from "../../shared/dialogs";
import { openSetting } from "../settings/navigation";
import { Row, settingText } from "../settings/rows";
import { openPairDialog, retry } from "./actions";

export const localEnvironmentEntry = settingText("settings.env.local", { keywords: ["local", "remote", "this computer", "daemon"] });

export const localEnvironmentAvailable = () => platform.os !== "web";

export function LocalConnectionIssue() {
  return (
    <If when={localEnvironment()}>
      {(env) => (
        <View class="flex-row items-center gap-2" testID="local-connection-issue">
          <Txt tone="warning" size="small" grow shrink>{connectionDetail(env())}</Txt>
          <If when={localEnvironmentAvailable() && env().connection === "offline"}>
            <Button variant="outline" label={t("remote.retry")} onPress={() => retry(env())} testID="local-retry" />
          </If>
        </View>
      )}
    </If>
  );
}

const changing = signal(false);

const offBody = () => (currentDaemonInfo()?.stopUnavailable ? t("settings.env.local.serviceBody") : t("settings.env.local.offBody"));

async function change(next: boolean) {
  const body = next ? t("settings.env.local.onBody") : offBody();
  const accepted = await askConfirm({
    title: next ? t("settings.env.local.onTitle") : t("settings.env.local.offTitle"),
    target: { icon: "laptop", name: desktopText("settings.env.thisMac") },
    body,
    action: next ? t("settings.env.local.turnOn") : t("settings.env.local.turnOff"),
    destructive: !next,
  });
  if (!accepted) return;
  changing.set(true);
  await reportAsync(setLocalEnvironmentEnabled(next));
  changing.set(false);
}

export function LocalEnvironmentGroup() {
  const enabled = localEnvironmentEnabled();
  return (
    <If when={localEnvironmentAvailable()}>
      <SettingGroup label={t("env.map.thisApp")} testID="env-this-app">
        <Row entry={localEnvironmentEntry} description={enabled ? t("settings.env.local.onHint") : t("settings.env.local.offHint")}>
          <Switch
            testID="env-local-switch"
            label={localEnvironmentEntry.label()}
            checked={enabled}
            disabled={changing()}
            onChange={(checked) => void change(checked)}
          />
        </Row>
      </SettingGroup>
    </If>
  );
}

export function ComputerOff() {
  const openEnvironments = () => {
    openSetting("environment", localEnvironmentEntry.id);
    setSettingsOpen(true);
  };
  return (
    <View class="flex-1 items-center justify-center gap-4 px-6" testID="computer-off">
      <Icon name="laptop" size={18} tone="3" />
      <View class="items-center gap-1">
        <Txt size="title" weight="medium">{t("empty.computerOff.title")}</Txt>
        <Txt size="small" tone="3">{t("empty.computerOff.body")}</Txt>
      </View>
      <View class="flex-row gap-2">
        <Button variant="outline" label={t("empty.computerOff.settings")} onPress={openEnvironments} testID="computer-off-settings" />
        <Button variant="solid" icon="plus" label={t("remote.add")} onPress={openPairDialog} testID="computer-off-add" />
      </View>
    </View>
  );
}
