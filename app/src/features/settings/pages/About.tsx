import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Row, SelectRow, settingText, Target } from "../rows";
import { prefs, setPref, updatePrefs } from "../prefs";
import { agentsIn, environments, localEnvironment } from "../../../store/session";
import {
  appBuildInfo, displayAppVersion, setUpdateChannel, updateMachine, updates,
} from "../../../store/updates";
import type { UpdateChannel } from "../../../store/types";
import { desktopText } from "../../../i18n/locale";
import { AppMark } from "../../../ui/AppMark";
import { Button } from "../../../ui/Button";
import { SettingBlock, SettingGroup, SettingHeroRow, SettingsHeader } from "../../../ui/Setting";
import { warningStatus, type Status } from "../../../ui/Status";
import { Txt } from "../../../ui/Txt";
import { environmentName } from "../../../shared/names";
import { currentDaemonInfo } from "../daemon";
import { closeSettings } from "../navigation";
import { reveal } from "../../../shared/feedback";
import { noticeTargets, runClock, updateRows, updateStatus, updateSummary, visibleUpdateRun } from "../../updates/progress";
import { appVersions, updateChannel } from "../../updates/presentation";
import { UpdateButton, UpdateMachines, UpdateNotes } from "../../updates/UpdatePanel";
import { formatAge } from "../../../i18n/format";
import { openWelcome } from "../../welcome/Welcome";
import { CopyButton } from "../../../shared/CopyButton";
import { problemText, recentProblems } from "../../../lib/problems";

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
    const reason = env.error ?? env.failure ?? env.restoreError;
    lines.push(`machine ${environmentName(env)} (${env.envId}) ${env.connection} daemon ${updateMachine(env.envId)?.current ?? "-"}${reason ? ` (${reason})` : ""}`);
    for (const agent of agentsIn(env.envId)) {
      lines.push(`  ${agent.agentId} ${agent.status} ${agent.version ?? "-"} ${agent.command}`);
    }
  }
  const problems = recentProblems();
  if (problems.length > 0) lines.push("problems", problemText(problems));
  return lines.join("\n");
}

const product = settingText("settings.about.product", { aliases: ["settings.about.version", "updates.check", "updates.everything"] });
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

function appStatus(now: number): Status | null {
  return updateStatus(now)
    ?? (noticeTargets().length ? warningStatus(t("updates.availableItems", { items: updateSummary() }), { testID: "about-app-update-available" }) : null);
}

function AppRow() {
  const now = runClock();
  const description = () => {
    const view = updates();
    if (!view.canSwitchChannel) return t("settings.about.version");
    const checked = view.checkedAt;
    if (checked == null) return t("settings.about.upToDate");
    return now() - checked < 60_000
      ? t("settings.about.checkedNow")
      : t("settings.about.checkedAgo", { time: formatAge(checked, now()) });
  };
  return (
    <SettingHeroRow
      testID="about-app"
      leading={<AppMark />}
      title={t("settings.about.product")}
      titleTrailing={
        <Txt size="code" tone="3" lines={1} shrink testID="about-version">
          {visibleUpdateRun()?.appTarget ? appVersions(updates()) : displayAppVersion()}
        </Txt>
      }
      description={description()}
      status={appStatus(now())}
    >
      <UpdateNotes variant="outline" />
      <UpdateButton testID="about-check-updates" />
    </SettingHeroRow>
  );
}

function MachineRows() {
  const now = runClock();
  const rows = computed(() => updateRows(now()));
  return (
    <If when={rows().length > 0}>
      <SettingBlock><UpdateMachines testID="about-update-machines" rows={rows()} /></SettingBlock>
    </If>
  );
}

const changingChannel = signal(false);

async function chooseChannel(next: UpdateChannel) {
  if (changingChannel()) return;
  changingChannel.set(true);
  const previous = prefs().updateChannel;
  try {
    await setPref("updateChannel", next);
    const result = await setUpdateChannel(next);
    if (!result.ok) {
      await updatePrefs((current) => current.updateChannel === next ? { ...current, updateChannel: previous } : current);
    }
    return result;
  } finally {
    changingChannel.set(false);
  }
}

export function AboutPage() {
  return (
    <View testID="settings-page-about">
      <SettingsHeader title={t("settings.page.about")} />
      <SettingGroup>
        <Target entry={product}><AppRow /></Target>
        <MachineRows />
        <SelectRow
          entry={channel}
          value={changingChannel() ? prefs().updateChannel ?? updates().channel : updates().channel}
          disabled={changingChannel() || !updates().canSwitchChannel || !!visibleUpdateRun() || updates().loadingApp}
          description={updates().canSwitchChannel ? t("updates.channelHint") : t("updates.channelUnavailable")}
          testID="about-update-channel"
          options={[
            { value: "stable", label: updateChannel("stable") },
            { value: "nightly", label: updateChannel("nightly") },
          ]}
          save={chooseChannel}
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
