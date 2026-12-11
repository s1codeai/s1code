import { resource, View } from "nsh";
import { t } from "nsh/i18n";
import { Row, SelectRow, settingText, Target } from "../rows";
import { agentsIn, appVersion, LOCAL, localEnvironment } from "../../../store/session";
import { desktopText } from "../../../i18n/locale";
import { reveal } from "../../../shared/feedback";
import { AppMark } from "../../../ui/AppMark";
import { Button } from "../../../ui/Button";
import { SettingGroup, SettingHeroRow, SettingsHeader } from "../../../ui/Setting";
import { Txt } from "../../../ui/Txt";
import { providerSummary } from "../providers/status";
import { daemonInfo } from "../../../store/settings";
import type { DaemonInfoView } from "../../../store/types";
import { settingsOnline, settingsTarget } from "../../environments/target";
import { SettingsScopeSentence } from "../SettingsScopeSentence";
import { currentDaemonInfo } from "../daemon";
import { closeSettings } from "../navigation";
import { updates } from "../../../store/updates";
import { openUpdates } from "../../updates/dialog";
import { MachineUpdateButton, UpdateSubtitle } from "../../updates/SettingsUpdates";
import { updateChannel } from "../../updates/presentation";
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
  const lines = [`s1code ${appVersion()}`];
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
  return (
    <View testID="settings-page-about">
      <SettingsHeader title={t("settings.page.about")} />
      <SettingsScopeSentence />
      <SettingGroup>
        <SettingHeroRow leading={<AppMark />} title={t("settings.about.product")} description={appVersion()}>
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
        <Row dense entry={product}>
          <Value text={appVersion()} />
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
        <SelectRow entry={channel} value={updates().channel} disabled description={t("updates.channelUnavailable")} testID="about-update-channel"
          options={[
            { value: "stable", label: updateChannel("stable") },
            { value: "nightly", label: updateChannel("nightly") },
          ]}
          save={() => Promise.resolve()} />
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
