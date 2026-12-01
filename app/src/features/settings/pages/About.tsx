import { View } from "nsh";
import { t } from "nsh/i18n";
import { agents, appVersion, source } from "../../../store/client";
import { AppMark } from "../../../ui/AppMark";
import { Button } from "../../../ui/Button";
import { SettingCard, SettingGroup, SettingHeroRow, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { Txt } from "../../../ui/Txt";
import { statusText } from "../common";
import { copyText } from "../../shell/feedback";
import { currentDaemonInfo, loadDaemonInfo } from "./Environment";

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

export function AboutPage() {
  loadDaemonInfo();
  return (
    <View testID="settings-page-about">
      <SettingsHeader title={t("settings.page.about")} />
      <View class="pt-6">
        <SettingCard>
          <SettingHeroRow leading={<AppMark />} title={t("settings.about.product")} description={appVersion()}>
            <Button variant="outline" icon="copy" label={t("settings.about.copy")} onPress={() => copyText(diagnostics())} testID="about-copy" />
          </SettingHeroRow>
        </SettingCard>
      </View>
      <SettingGroup label={t("settings.group.versions")}>
        <SettingRow dense title={t("settings.about.product")}>
          <Value text={appVersion()} />
        </SettingRow>
        <If when={currentDaemonInfo()}>
          {(daemon) => (
            <>
              <SettingRow dense title={t("settings.about.daemon")}>
                <Value text={daemon().daemonVersion} />
              </SettingRow>
              <SettingRow dense title={t("settings.about.protocol")}>
                <Value text={daemon().protocol} />
              </SettingRow>
            </>
          )}
        </If>
        <If when={source() !== "live"}>
          <SettingRow dense title={t("settings.about.daemon")}>
            <Value text={t("settings.env.replay")} />
          </SettingRow>
        </If>
        <Each of={agents()} key={(agent) => agent.agentId}>
          {(agent) => (
            <SettingRow dense title={agent().name}>
              <Value text={agent().version ?? statusText(agent())} />
            </SettingRow>
          )}
        </Each>
      </SettingGroup>
    </View>
  );
}
