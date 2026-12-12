import { View } from "nsh";
import { t } from "nsh/i18n";
import { Row, SelectRow, settingText } from "../rows";
import { setPref } from "../prefs";
import { agentsIn, environments, localEnvironment } from "../../../store/session";
import { appBuildInfo, displayAppVersion, setUpdateChannel, updateBusy, updateMachine, updates } from "../../../store/updates";
import type { UpdateChannel } from "../../../store/types";
import { desktopText } from "../../../i18n/locale";
import { AppMark } from "../../../ui/AppMark";
import { Button } from "../../../ui/Button";
import { SettingGroup, SettingHeroRow, SettingsHeader } from "../../../ui/Setting";
import { busyStatus, errorStatus, warningStatus, type Status } from "../../../ui/Status";
import { Txt } from "../../../ui/Txt";
import { environmentName } from "../../../shared/names";
import { currentDaemonInfo } from "../daemon";
import { closeSettings } from "../navigation";
import { reportAsync, reveal } from "../../../shared/feedback";
import { openUpdates } from "../../updates/dialog";
import { appUpdateLabel, appVersions, updateChannel, updateFailure } from "../../updates/presentation";
import { openWelcome } from "../../welcome/Welcome";
import { CopyButton } from "../../../shared/CopyButton";

function diagnostics(): string {
  const build = appBuildInfo();
  const display = displayAppVersion();
  const lines = [build.packageBuild != null
    ? `s1code ${display} (package build ${build.packageBuild}, shell ${build.shellVersion}${build.shellBuild != null ? ` build ${build.shellBuild}` : ""})`
    : `s1code ${display}`];
  lines.push(`channel ${updates().channel}`);
  const daemon = currentDaemonInfo();
  if (daemon) {
    lines.push(`s1-daemon ${daemon.daemonVersion} (protocol ${daemon.protocol}, pid ${daemon.pid})`);
    lines.push(`home ${daemon.home}`);
    lines.push(`settings ${daemon.settingsPath}`);
    lines.push(`database ${daemon.databasePath}`);
    lines.push(`socket ${daemon.socket}`);
    if (daemon.logPath) lines.push(`log ${daemon.logPath}`);
    if (daemon.shellPath) lines.push(`PATH ${daemon.shellPath}`);
  }
  for (const env of environments()) {
    lines.push(`machine ${environmentName(env)} (${env.envId}) ${env.connection} daemon ${updateMachine(env.envId)?.current ?? "-"}`);
    for (const agent of agentsIn(env.envId)) {
      lines.push(`  ${agent.agentId} ${agent.status} ${agent.version ?? "-"} ${agent.command}`);
    }
  }
  return lines.join("\n");
}

const product = settingText("settings.about.product", { aliases: ["settings.about.version", "updates.check"] });
const channel = settingText("updates.channel");
const setup = settingText("welcome.reopenTitle", { keywords: ["welcome", "onboarding", "install", "import"] });
const copy = settingText("settings.about.copy", { keywords: ["diagnostics", "bug", "report", "daemon", "version"] });
const logs = settingText("settings.about.logs", { keywords: ["log", "daemon", "debug"] });

const localLog = () => currentDaemonInfo()?.logPath ?? null;

export const aboutRows = () => [
  product,
  channel,
  ...(localEnvironment() ? [setup] : []),
  copy,
  ...(localLog() ? [logs] : []),
];

function appStatus(): Status | null {
  const view = updates();
  if (view.loadingApp) return busyStatus(t("updates.checking"), { testID: "about-app-checking" });
  if (view.appFailure) return errorStatus(t("updates.appCheckFailed", { reason: updateFailure(view.appFailure) }), { testID: "about-app-update-failure" });
  if (view.appTarget) {
    const available = view.appKind === "package" || view.appShell
      ? t("updates.appOffer", { item: appUpdateLabel(view), versions: appVersions(view) })
      : t("updates.available", { current: view.shellVersion, target: view.appTarget });
    return warningStatus(view.appCanInstall
      ? available
      : t("updates.appManual", { version: view.appTarget }), { testID: "about-app-update-available" });
  }
  return null;
}

function AppRow() {
  const available = () => Boolean(updates().appTarget);
  return (
    <SettingHeroRow
      testID="about-app"
      leading={<AppMark />}
      title={t("settings.about.product")}
      titleTrailing={<Txt size="code" tone="3" lines={1} testID="about-version">{displayAppVersion()}</Txt>}
      description={updates().canSwitchChannel ? t("settings.about.upToDate") : t("settings.about.version")}
      status={appStatus()}
    >
      <Button
        variant="outline"
        icon={available() ? "arrow-down" : "refresh"}
        label={available() ? t("updates.updateApp") : t("updates.check")}
        disabled={updateBusy() || updates().loadingApp}
        busy={updates().loadingApp}
        onPress={() => openUpdates(updates().canSwitchChannel ? "app" : "everything")}
        testID="about-check-updates"
      />
    </SettingHeroRow>
  );
}

export function AboutPage() {
  return (
    <View testID="settings-page-about">
      <SettingsHeader title={t("settings.page.about")} trailing={
        <If when={updates().canSwitchChannel}>
          <Button testID="about-update-all" icon={updates().hasUpdates ? "arrow-down" : "refresh"}
            disabled={updateBusy()} variant="outline" label={updates().hasUpdates ? t("updates.everything") : t("updates.checkAll")}
            onPress={() => openUpdates()} />
        </If>
      } />
      <SettingGroup>
        <AppRow />
        <SelectRow
          entry={channel}
          value={updates().channel}
          disabled={!updates().canSwitchChannel || updateBusy() || updates().loadingApp}
          description={updates().canSwitchChannel ? t("updates.channelHint") : t("updates.channelUnavailable")}
          testID="about-update-channel"
          options={[
            { value: "stable", label: updateChannel("stable") },
            { value: "nightly", label: updateChannel("nightly") },
          ]}
          save={async (next: UpdateChannel) => {
            const result = await setUpdateChannel(next);
            if (!result.ok) {
              await reportAsync(Promise.resolve(result));
              return;
            }
            await setPref("updateChannel", next);
          }}
        />
        <If when={localEnvironment()}>
          <Row entry={setup} description={t("welcome.reopenHint")}>
            <Button variant="outline" label={t("welcome.reopen")} onPress={() => {
              closeSettings();
              openWelcome();
            }} testID="about-open-welcome" />
          </Row>
        </If>
      </SettingGroup>
      <SettingGroup label={t("settings.group.diagnostics")}>
        <Row entry={copy} description={t("settings.about.copyHint")}>
          <CopyButton variant="outline" label={t("settings.env.copy")} text={diagnostics} testID="about-copy" />
        </Row>
        <If when={localLog()}>
          {(path) => (
            <Row entry={logs} description={t("settings.about.logsHint")}>
              <Button variant="outline" label={desktopText("settings.env.reveal")} onPress={() => reveal(path())} testID="about-logs" />
            </Row>
          )}
        </If>
      </SettingGroup>
    </View>
  );
}
