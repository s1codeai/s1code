import { View } from "nsh";
import { t } from "nsh/i18n";
import { Row, SelectRow, settingText, Target } from "../rows";
import { agents, appVersion } from "../../../store/session";
import { AppMark } from "../../../ui/AppMark";
import { Button } from "../../../ui/Button";
import { SettingCard, SettingGroup, SettingHeroRow, SettingsHeader } from "../../../ui/Setting";
import { Txt } from "../../../ui/Txt";
import { providerSummary } from "../providers/status";
import { copyText } from "../../../shared/feedback";
import { currentDaemonInfo } from "../daemon";
import { closeSettings } from "../navigation";
import { LOCAL } from "../../../store/session";
import { updates } from "../../../store/updates";
import { openUpdates } from "../../updates/dialog";
import { MachineUpdateButton, UpdateSubtitle } from "../../updates/SettingsUpdates";
import { updateChannel } from "../../updates/presentation";
import { openWelcome } from "../../welcome/Welcome";

function Value(props: { text: string }) {
  return (
    <Txt size="code" tone="2" lines={1}>
      {props.text}
    </Txt>
  );
}

function diagnostics(): string {
  const daemon = currentDaemonInfo();
  const lines = [`s1code ${appVersion()}`];
  if (daemon) {
    lines.push(`s1-daemon ${daemon.daemonVersion} (protocol ${daemon.protocol}, pid ${daemon.pid})`);
    lines.push(`home ${daemon.home}`);
  }
  for (const agent of agents()) {
    lines.push(`${agent.agentId} ${agent.status} ${agent.version ?? "-"} ${agent.command}`);
  }
  return lines.join("\n");
}

const copy = settingText("settings.about.copy");
const setup = settingText("welcome.reopenTitle", { keywords: ["welcome", "onboarding", "install", "import"] });
const product = settingText("settings.about.product", { aliases: ["settings.group.versions"] });
const channel = settingText("updates.channel");
const daemonVersion = settingText("settings.about.daemon");
const protocol = settingText("settings.about.protocol");
const agentVersion = (id: string, name: string) => settingText("settings.group.versions", { scope: id, label: name });

export const aboutRows = () => [
  copy,
  setup,
  product,
  channel,
  ...(currentDaemonInfo() ? [daemonVersion, protocol] : []),
  ...agents().map((agent) => agentVersion(agent.agentId, agent.name)),
];

export function AboutPage() {
  return (
    <View testID="settings-page-about">
      <SettingsHeader title={t("settings.page.about")} />
      <View class="pt-6">
        <SettingCard>
          <SettingHeroRow leading={<AppMark />} title={t("settings.about.product")} description={appVersion()}>
            <Target entry={copy}>
              <Button variant="outline" icon="copy" label={copy.label()} onPress={() => copyText(diagnostics())} testID="about-copy" />
            </Target>
          </SettingHeroRow>
        </SettingCard>
      </View>
      <SettingGroup>
        <Row entry={setup} description={t("welcome.reopenHint")}>
          <Button variant="outline" label={t("welcome.reopen")} onPress={() => {
            closeSettings();
            openWelcome();
          }} testID="about-open-welcome" />
        </Row>
      </SettingGroup>
      <SettingGroup label={t("settings.group.versions")}>
        <Row dense entry={product}>
          <Value text={appVersion()} />
          <Button variant="outline" icon="refresh" label={t("updates.check")} onPress={() => openUpdates("everything", undefined, undefined, true)} testID="about-check-updates" />
        </Row>
        <If when={currentDaemonInfo()}>
          {(daemon) => (
            <>
              <Row dense entry={daemonVersion} detail={<UpdateSubtitle envId={LOCAL} />}>
                <Value text={daemon().daemonVersion} />
                <MachineUpdateButton envId={LOCAL} />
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
