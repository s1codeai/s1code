import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Row, SelectRow, settingText } from "../rows";
import { setPref } from "../prefs";
import { agentsIn, environments, localEnvironment } from "../../../store/session";
import {
  appBuildInfo, checkUpdates, displayAppVersion, laterUpdates, setUpdateChannel, updateBusy, updateMachine, updates,
} from "../../../store/updates";
import type { UpdateChannel, UpdateRunView } from "../../../store/types";
import { desktopText } from "../../../i18n/locale";
import { AppMark } from "../../../ui/AppMark";
import { Button } from "../../../ui/Button";
import { SettingGroup, SettingHeroRow, SettingsHeader } from "../../../ui/Setting";
import { busyStatus, errorStatus, warningStatus, type Status } from "../../../ui/Status";
import { Popover, popoverRoom } from "../../../ui/Popover";
import { Txt } from "../../../ui/Txt";
import { environmentName } from "../../../shared/names";
import { currentDaemonInfo } from "../daemon";
import { closeSettings } from "../navigation";
import { reportAsync, reveal } from "../../../shared/feedback";
import { UpdateNotice } from "../../updates/UpdateNotice";
import { requestUpdates } from "../../updates/dialog";
import { checkingUpdates, noticeTargets, runClock, runStatus, updateSummary, visibleUpdateRun } from "../../updates/progress";
import { appUpdateLabel, appVersions, checkFailures, updateChannel } from "../../updates/presentation";
import { formatAge } from "../../../i18n/format";
import { openWelcome } from "../../welcome/Welcome";
import { CopyButton } from "../../../shared/CopyButton";
import { canStopLocal, desktopExit, quitApp, quitCompletely, stoppingLocal } from "../../shell/lifecycle";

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
  return lines.join("\n");
}

const product = settingText("settings.about.product", { aliases: ["settings.about.version", "updates.check"] });
const channel = settingText("updates.channel");
const setup = settingText("welcome.reopenTitle", { keywords: ["welcome", "onboarding", "install", "import"] });
const copy = settingText("settings.about.copy", { keywords: ["diagnostics", "bug", "report", "daemon", "version"] });
const logs = settingText("settings.about.logs", { keywords: ["log", "daemon", "debug"] });
const quit = settingText("desktop.quit", { keywords: ["exit"] });
const quitAll = settingText("desktop.quitAll", { keywords: ["daemon", "exit"] });

const localLog = () => currentDaemonInfo()?.logPath ?? null;

export const aboutRows = () => [
  product,
  channel,
  ...(localEnvironment() ? [setup] : []),
  copy,
  ...(localLog() ? [logs] : []),
  ...(desktopExit ? [quit, quitAll] : []),
];

function offerStatus(): Status | null {
  const view = updates();
  const targets = noticeTargets();
  if (view.appTarget && targets.length <= 1) {
    const available = view.appKind === "package" || view.appShell
      ? t("updates.appOffer", { item: appUpdateLabel(view), versions: appVersions(view) })
      : t("updates.available", { current: view.shellVersion, target: view.appTarget });
    return warningStatus(view.appCanInstall
      ? available
      : t("updates.appManual", { version: view.appTarget }), { testID: "about-app-update-available" });
  }
  return targets.length ? warningStatus(t("updates.availableItems", { items: updateSummary() }), { testID: "about-app-update-available" }) : null;
}

function appStatus(now: number): Status | null {
  const run = visibleUpdateRun();
  if (run) return runStatus(run, now);
  if (checkingUpdates()) return busyStatus(t("updates.checking"), { testID: "about-app-checking" });
  const failures = checkFailures(updates());
  if (failures.length) return errorStatus(failures.join(" "), { testID: "about-app-update-failure" });
  return offerStatus();
}

function AppUpdateButton() {
  const shown = signal(false);
  const room = popoverRoom(shown);
  const fit = () => room.fit("bottom");
  const available = () => noticeTargets().length > 0;
  const label = () => {
    if (checkingUpdates()) return t("updates.checkingShort");
    return available() ? t("updates.view") : t("updates.check");
  };
  const change = (open: boolean) => {
    shown.set(open);
    if (open && !available() && !checkingUpdates()) checkUpdates("everything", true);
  };
  return (
    <Popover open={shown()} onOpenChange={change} placement={fit().placement} align="end"
      trigger={<Button testID="about-check-updates" buttonRef={room.ref} variant="outline"
        icon={available() ? "arrow-down" : "refresh"} label={label()} selected={shown()} />}>
      <UpdateNotice close={() => shown.set(false)} height={fit().height} />
    </Popover>
  );
}

function runAction(run: UpdateRunView) {
  if (run.phase === "countdown") return { label: t("updates.later"), press: laterUpdates };
  if (run.phase === "finished") return { label: t("updates.retry"), press: () => requestUpdates("failed") };
  return { label: t("updates.updating"), press: undefined };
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
      titleTrailing={<Txt size="code" tone="3" lines={1} testID="about-version">{displayAppVersion()}</Txt>}
      description={description()}
      status={appStatus(now())}
    >
      <If when={visibleUpdateRun()} else={<AppUpdateButton />}>{(run) => (
        <Button testID="about-check-updates" variant="outline"
          icon={run().phase === "finished" ? "refresh" : undefined}
          label={runAction(run()).label} disabled={!runAction(run()).press} onPress={() => runAction(run()).press?.()} />
      )}</If>
    </SettingHeroRow>
  );
}

export function AboutPage() {
  return (
    <View testID="settings-page-about">
      <SettingsHeader title={t("settings.page.about")} />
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
      <If when={desktopExit}>
        <SettingGroup>
          <Row entry={quit} description={t("desktop.quitHint")}>
            <Button variant="outline" label={quit.label()} disabled={stoppingLocal()} onPress={quitApp} testID="quit-app" />
          </Row>
          <Row entry={quitAll} description={canStopLocal() ? t("desktop.quitAllHint") : t("desktop.quitAllUnavailable")}>
            <Button variant="outline" label={quitAll.label()} disabled={!canStopLocal()} busy={quitCompletely.busy()} onPress={() => void quitCompletely()} testID="quit-completely" />
          </Row>
        </SettingGroup>
      </If>
    </View>
  );
}
