import { openUrl, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Row, SelectRow, settingText, Target } from "../rows";
import { setPref } from "../prefs";
import { agentsIn, LOCAL, localEnvironment } from "../../../store/session";
import { appBuildInfo, displayAppVersion, setUpdateChannel, updateBusy, updates } from "../../../store/updates";
import type { UpdateChannel } from "../../../store/types";
import { desktopText } from "../../../i18n/locale";
import { AppMark } from "../../../ui/AppMark";
import { Button } from "../../../ui/Button";
import { Markdown } from "../../../ui/Markdown";
import { SettingGroup, SettingHeroRow, SettingsHeader } from "../../../ui/Setting";
import { Txt } from "../../../ui/Txt";
import { providerSummary } from "../providers/status";
import { daemonInfo } from "../../../store/settings";
import type { DaemonInfoView } from "../../../store/types";
import { settingsOnline, settingsTarget } from "../../environments/target";
import { SettingsScopeSentence } from "../SettingsScopeSentence";
import { currentDaemonInfo } from "../daemon";
import { closeSettings } from "../navigation";
import { reportAsync, reveal } from "../../../shared/feedback";
import { openUpdates } from "../../updates/dialog";
import { MachineUpdateButton, UpdateSubtitle } from "../../updates/SettingsUpdates";
import { updateChannel, updateFailure } from "../../updates/presentation";
import { openWelcome } from "../../welcome/Welcome";
import { CopyButton } from "../../../shared/CopyButton";

function Value(props: { text: string }) {
  return (
    <Txt size="code" tone="2" lines={1}>
      {props.text}
    </Txt>
  );
}

const agents = () => agentsIn(settingsTarget());

function diagnostics(daemon: DaemonInfoView | null): string {
  const build = appBuildInfo();
  const display = displayAppVersion();
  const versionLine = build.packageBuild != null
    ? `s1code ${display} (package build ${build.packageBuild}, shell ${build.shellVersion}${build.shellBuild != null ? ` build ${build.shellBuild}` : ""})`
    : `s1code ${display}`;
  const lines = [versionLine];
  if (daemon) {
    lines.push(`s1-daemon ${daemon.daemonVersion} (protocol ${daemon.protocol}, pid ${daemon.pid})`);
    lines.push(`home ${daemon.home}`);
    lines.push(`settings ${daemon.settingsPath}`);
    lines.push(`database ${daemon.databasePath}`);
    lines.push(`socket ${daemon.socket}`);
    if (daemon.logPath) lines.push(`log ${daemon.logPath}`);
    if (daemon.shellPath) lines.push(`PATH ${daemon.shellPath}`);
  }
  for (const agent of agents()) {
    lines.push(`${agent.agentId} ${agent.status} ${agent.version ?? "-"} ${agent.command}`);
  }
  return lines.join("\n");
}

const copy = settingText("settings.about.copy");
const logs = settingText("settings.about.logs", { keywords: ["log", "daemon", "debug"] });
const setup = settingText("welcome.reopenTitle", { keywords: ["welcome", "onboarding", "install", "import"] });
const product = settingText("settings.about.product", { aliases: ["settings.group.versions"] });
const channel = settingText("updates.channel");
const daemonVersion = settingText("settings.about.daemon");
const protocol = settingText("settings.about.protocol");
const agentVersion = (id: string, name: string) => settingText("settings.group.versions", { scope: id, label: name });

const localLog = () => (settingsTarget() === LOCAL ? currentDaemonInfo()?.logPath ?? null : null);

export const aboutRows = () => [
  copy,
  ...(localLog() ? [logs] : []),
  ...(localEnvironment() ? [setup] : []),
  product,
  channel,
  ...(settingsOnline() ? [daemonVersion, protocol] : []),
  ...agents().map((agent) => agentVersion(agent.agentId, agent.name)),
];

export function AboutPage() {
  const remote = resource(
    () => settingsTarget() !== LOCAL && settingsOnline() ? settingsTarget() : null,
    (envId) => envId ? daemonInfo(envId) : null,
  );
  const daemon = () => {
    if (!settingsOnline()) return null;
    if (settingsTarget() === LOCAL) return currentDaemonInfo();
    return remote.loading() ? null : remote() ?? null;
  };
  const notesOpen = signal(false);
  const displayVersion = () => displayAppVersion();
  const appDetail = () => {
    const view = updates();
    const notes = view.appNotes;
    const failure = view.loadingApp ? undefined : view.appFailure;
    if (!view.appTarget && !failure) return undefined;
    return (
      <View class="min-w-0 gap-1">
        <If when={view.appTarget}>
          {(target) => (
            <Txt size="small" tone="warning" testID="about-app-update-available">
              {view.appCanInstall
                ? t("updates.available", { current: displayVersion(), target: target() })
                : t("updates.appManual", { version: target() })}
            </Txt>
          )}
        </If>
        <If when={failure}>
          {(err) => (
            <Txt size="small" tone="destructive" testID="about-app-update-failure">
              {t("updates.appCheckFailed", { reason: updateFailure(err()) })}
            </Txt>
          )}
        </If>
        <If when={notes}>
          {(body) => (
            <View class="items-start gap-1">
              <Button
                testID="about-release-notes-toggle"
                icon={notesOpen() ? "chevron-down" : "chevron-right"}
                label={t("updates.releaseNotes")}
                onPress={() => notesOpen.set(!notesOpen())}
              />
              <If when={notesOpen()}>
                <View class="w-full rounded-(--radius-box) border border-line-1 bg-surface-1 p-2.5" testID="about-release-notes">
                  <Markdown text={body()} size="small" />
                </View>
              </If>
            </View>
          )}
        </If>
      </View>
    );
  };
  return (
    <View testID="settings-page-about">
      <SettingsHeader title={t("settings.page.about")} />
      <SettingsScopeSentence />
      <SettingGroup>
        <SettingHeroRow leading={<AppMark />} title={t("settings.about.product")} description={displayVersion()}>
          <Target entry={copy}>
            <CopyButton variant="outline" label={copy.label()} text={() => diagnostics(daemon())} testID="about-copy" />
          </Target>
        </SettingHeroRow>
        <If when={localLog()}>
          {(path) => (
            <Row entry={logs}>
              <Button variant="outline" label={desktopText("settings.env.reveal")} onPress={() => reveal(path())} testID="about-logs" />
            </Row>
          )}
        </If>
        <If when={localEnvironment()}>
          <Row entry={setup} description={t("welcome.reopenHint")}>
            <Button variant="outline" label={t("welcome.reopen")} onPress={() => {
              closeSettings();
              openWelcome();
            }} testID="about-open-welcome" />
          </Row>
        </If>
      </SettingGroup>
      <SettingGroup label={t("settings.group.versions")}>
        <Row dense entry={product} detail={appDetail()}>
          <Value text={displayVersion()} />
          <If when={updates().appTarget && !updates().appCanInstall ? updates().appUrl : undefined}>
            {(url) => (
              <Button
                variant="outline"
                icon="arrow-down"
                label={t("updates.openDownload")}
                onPress={() => void openUrl(url())}
                testID="about-download-update"
              />
            )}
          </If>
          <Button variant="outline" icon="refresh" label={t("updates.check")} onPress={() => openUpdates("everything", undefined, undefined, true)} testID="about-check-updates" />
        </Row>
        <If when={daemon()}>
          {(daemon) => (
            <>
              <Row dense entry={daemonVersion} detail={<UpdateSubtitle envId={settingsTarget()} />}>
                <Value text={daemon().daemonVersion} />
                <MachineUpdateButton envId={settingsTarget()} />
              </Row>
              <Row dense entry={protocol}>
                <Value text={daemon().protocol} />
              </Row>
            </>
          )}
        </If>
        <SelectRow
          entry={channel}
          value={updates().channel}
          disabled={!updates().canSwitchChannel || updateBusy()}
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
        <Each of={agents()} key={(agent) => agent.agentId}>
          {(agent) => (
            <Row dense entry={agentVersion(agent().agentId, agent().name)}>
              <Value text={agent().version ?? providerSummary(agent(), false)} />
            </Row>
          )}
        </Each>
      </SettingGroup>
    </View>
  );
}
