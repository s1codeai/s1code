import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Row, SelectRow, settingText } from "../rows";
import { setPref } from "../prefs";
import { agentsIn, environments, localEnvironment, LOCAL } from "../../../store/session";
import {
  appBuildInfo, displayAppVersion, setUpdateChannel, updateMachine, updates,
} from "../../../store/updates";
import type { UpdateChannel, UpdateMachineView } from "../../../store/types";
import { desktopText } from "../../../i18n/locale";
import { firstBy } from "../../../lib/collections";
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
import { canPreviewUpdates, UpdatePreview } from "../../updates/UpdatePreview";
import { UpdateDetails } from "../../updates/SidebarUpdate";
import { updateAction } from "../../updates/actions";
import { IconButton } from "../../../ui/IconButton";
import { machineNotice } from "../../updates/notice";
import { checkingUpdates, noticeTargets, runClock, runStatus, updateSummary, visibleUpdateRun } from "../../updates/progress";
import { appUpdateLabel, appVersions, checkFailure, progressText, skipText, updateChannel, updateMachineName } from "../../updates/presentation";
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
  const failure = checkFailure(updates());
  if (failure) return errorStatus(failure, { testID: "about-app-update-failure" });
  return offerStatus();
}

function AppUpdateButton() {
  const shown = signal(false);
  const room = popoverRoom(shown);
  const fit = () => room.fit("bottom");
  const action = () => updateAction();
  const available = () => !!visibleUpdateRun() || noticeTargets().length > 0;
  const preview = () => !shown() && canPreviewUpdates() ? <UpdatePreview /> : undefined;
  const press = () => {
    if (!available() || !action().press) shown.set(true);
    action().press?.();
  };
  return (
    <>
      <Popover open={shown()} onOpenChange={shown.set} placement={fit().placement} align="end" size="large" trigger={
        <IconButton opensPopup buttonRef={room.ref} testID="about-update-details" icon="info" label={t("updates.details")} selected={shown()} tip={shown() ? false : undefined} tooltip={preview()} />
      }>
        <UpdateDetails close={() => shown.set(false)} height={fit().height} />
      </Popover>
      <Button testID="about-check-updates" variant={visibleUpdateRun()?.phase === "ready" ? "update" : "outline"}
        icon={action().icon} label={action().label} tooltip={preview()} disabled={(!!visibleUpdateRun() && !action().press) || checkingUpdates()} onPress={press} />
    </>
  );
}

function EnvironmentUpdates() {
  const localApp = (row: UpdateMachineView) => row.envId === LOCAL && !!updates().appTarget && updates().appCanInstall;
  const running = computed(() => firstBy(visibleUpdateRun()?.machines ?? [], row => row.envId));
  const rows = computed(() => updates().machines.filter(machine => localApp(machine) || machineNotice(machine)
    || running().has(machine.envId)));
  const status = (machine: UpdateMachineView) => {
    const run = visibleUpdateRun();
    if (localApp(machine)) {
      if (!run) return appVersions(updates());
      if (run.appError) return progressText("failed");
      if (run.phase === "ready") return progressText("ready");
      if (run.phase === "updating" && run.appTarget) return run.appPercent == null
        ? progressText("downloading") : t("updates.percent", { percent: run.appPercent });
    }
    const active = running().get(machine.envId);
    if (active) return active.progress === "downloading" && active.percent != null
      ? t("updates.percent", { percent: active.percent }) : progressText(active.progress);
    if (localApp(machine)) return appVersions(updates());
    if (machine.skip) return skipText(machine);
    return t("updates.versions", { current: machine.current ?? "—", target: machine.target ?? "—" });
  };
  return (
    <If when={rows().length > 0}>
      <View class="mx-3 gap-2 border-t border-line-1 py-2.5" testID="about-update-machines" accessibilityLabel={t("updates.machines")}>
        <Each of={rows()} key={(row) => row.envId}>{(row) => (
          <View class="min-w-0 flex-row items-center justify-between gap-2">
            <Txt size="small" tone="2" shrink lines={1}>{updateMachineName(row().envId, row().label)}</Txt>
            <Txt size="small" tone="3" shrink lines={1} tabular>{status(row())}</Txt>
          </View>
        )}</Each>
      </View>
    </If>
  );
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
      <AppUpdateButton />
    </SettingHeroRow>
  );
}

export function AboutPage() {
  return (
    <View testID="settings-page-about">
      <SettingsHeader title={t("settings.page.about")} />
      <SettingGroup>
        <AppRow />
        <EnvironmentUpdates />
        <SelectRow
          entry={channel}
          value={updates().channel}
          disabled={!updates().canSwitchChannel || !!visibleUpdateRun() || updates().loadingApp}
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
