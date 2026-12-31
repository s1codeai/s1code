import { View } from "nsh";
import { t } from "nsh/i18n";
import { persist } from "../../../shared/feedback";
import { hasPermission } from "../../../store/session";
import { agentSettings, saveAgentSettings, saveProvider } from "../../../store/settings";
import type { AgentSettingsView, AgentView } from "../../../store/types";
import { AgentLogo } from "../../../ui/AgentLogo";
import { SettingBlock, SettingGroup } from "../../../ui/Setting";
import { Txt } from "../../../ui/Txt";
import { settingsTarget as env } from "../../environments/target";
import { settingText, SwitchRow, Target } from "../rows";
import { SubpageHeader } from "../SubpageHeader";
import { accountName } from "./accounts";
import { EnvironmentEditor } from "./EnvironmentEditor";
import { runtimeEntries, RuntimeFields, type RuntimeEntries } from "./runtime";
import { forCommand } from "./selection";

export function commandRows(agent: AgentView) {
  const runtime: RuntimeEntries = Object.fromEntries(Object.entries(runtimeEntries(agent.kind)).map(([field, entry]) => [field, forCommand(agent, entry)]));
  return {
    runtime,
    autoCompact: forCommand(agent, settingText("context.autoCompact")),
    env: forCommand(agent, settingText("settings.agent.env", { aliases: ["settings.agent.addVar"] })),
  };
}

export function CommandPage(props: { agent: AgentView }) {
  const id = () => props.agent.agentId;
  const config = () => agentSettings(id(), env());
  const writable = () => hasPermission(env(), "providersManage");
  const entries = () => commandRows(props.agent);
  const save = (change: Partial<AgentSettingsView>) => persist(saveProvider("patch", id(), props.agent.kind, change, env()));
  return (
    <View testID={`agent-command-${id()}`}>
      <SubpageHeader parent={accountName(props.agent)} title={t("settings.agents.command")} lead={<AgentLogo kind={props.agent.kind} size={18} />} />
      <SettingGroup label={t("settings.provider.command")}>
        <SettingBlock>
          <RuntimeFields kind={props.agent.kind} config={config()} disabled={!writable()} id={`provider-${id()}`}
            entries={entries().runtime} onChange={(field, value) => save({ [field]: value })} />
        </SettingBlock>
        <If when={props.agent.capabilities.autoCompact}>
          <SwitchRow
            entry={entries().autoCompact}
            description={t("settings.agent.autoCompactHint")}
            testID={`provider-${id()}-auto-compact`}
            checked={config().autoCompact}
            disabled={!writable()}
            save={(checked) => saveAgentSettings(id(), { autoCompact: checked }, env())}
          />
        </If>
      </SettingGroup>
      <Target entry={entries().env}>
        <SettingGroup label={t("settings.agent.env")} testID="provider-environment">
          <SettingBlock>
            <EnvironmentEditor values={config().env} disabled={!writable()} save={(values) => save({ env: values })} />
          </SettingBlock>
        </SettingGroup>
      </Target>
      <View class="gap-0.5 px-3 pt-3">
        <Txt size="small" tone="4">{t("settings.effect.runtime")}</Txt>
        <Txt size="small" tone="4" testID="provider-instance-id">{t("settings.agents.id", { id: id() })}</Txt>
      </View>
    </View>
  );
}
