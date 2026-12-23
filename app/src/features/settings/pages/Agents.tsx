import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../../i18n/format";
import { pending } from "../../../lib/timers";
import { settingsSubpage } from "../../../shared/dialogs";
import { persist } from "../../../shared/feedback";
import { agentOf, agentsIn, hasPermission, settingsIn } from "../../../store/session";
import { refreshAgents, saveMaintenance, saveProvider } from "../../../store/settings";
import type { AgentView } from "../../../store/types";
import { AgentLogo } from "../../../ui/AgentLogo";
import { Avatar } from "../../../ui/Avatar";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { IconButton } from "../../../ui/IconButton";
import { SettingCard, SettingRow, SettingsHeader, RowArrow } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { settingsTarget as env } from "../../environments/target";
import { AgentMaintenanceRows, agentUpdate, AgentUpdateButton } from "../../updates/SettingsUpdates";
import { TightestLimit } from "../../usage/LimitMeters";
import { openSubpage } from "../navigation";
import { AccountPage, accountRows } from "../providers/AccountPage";
import { accountInitial, accountTitle, agentGroups, type AgentGroup } from "../providers/accounts";
import { AddAgentPage } from "../providers/AddAgent";
import { CommandPage } from "../providers/CommandPage";
import { recheckAgents } from "../providers/recheck";
import { locateAgent } from "../providers/selection";
import { accountProblem, checkedLabel, missing, providerSummary, signedOut } from "../providers/status";
import { supportsLogin } from "../providers/Login";
import { LinkRow, SelectRow, settingText, SwitchRow } from "../rows";
import { ControlRow } from "../../../ui/ControlRow";
import { settingsMachineChoice, SettingsScope } from "../SettingsScope";

const rows = {
  add: settingText("settings.agents.add", { keywords: ["ACP", "API key", "provider"] }),
  agentUpdateChecks: settingText("settings.agentUpdateChecks", { aliases: ["updates.updateAll"] }),
  healthInterval: settingText("settings.healthInterval"),
};

export const agentsRows = () => [...Object.values(rows), ...agentsIn(env()).flatMap(accountRows)];

const writable = () => hasPermission(env(), "providersManage");
const open = (agent: AgentView) => openSubpage({ kind: "agent", id: agent.agentId });

function AccountRow(props: { agent: AgentView; nested: boolean; now: number }) {
  const id = () => props.agent.agentId;
  const problem = () => accountProblem(props.agent);
  return (
    <SettingRow
      testID={`provider-row-${id()}`}
      title={props.nested ? accountTitle(props.agent) : props.agent.name}
      status={problem()}
      description={providerSummary(props.agent, false)}
      nested={props.nested}
      leading={
        <If when={props.nested} else={<AgentLogo kind={props.agent.kind} size={18} />}>
          <Avatar name={accountInitial(props.agent)} size={20} square />
        </If>
      }
      onPress={() => open(props.agent)}
    >
      <If when={props.agent.enabled && !problem()}>
        <TightestLimit agent={props.agent} now={props.now} testID={`provider-limit-${id()}`} />
      </If>
      <If when={props.agent.enabled && !props.nested ? agentUpdate(env(), id()) : undefined}>
        {(update) => <AgentUpdateButton envId={env()} agent={update()} open={() => open(props.agent)} />}
      </If>
      <If when={signedOut(props.agent) && supportsLogin(props.agent.kind)}>
        <Button variant="outline" label={t("settings.provider.signIn")} disabled={!writable()} testID={`provider-fix-${id()}`}
          onPress={() => openSubpage({ kind: "agent", id: id(), action: "signIn" })} />
      </If>
      <If when={missing(props.agent)}>
        <Button variant="outline" label={t("settings.provider.locate")} disabled={!writable()} testID={`provider-fix-${id()}`}
          onPress={() => locateAgent(id(), env())} />
      </If>
      <Switch
        testID={`provider-toggle-${id()}`}
        label={t("settings.agent.enabled", { agent: props.agent.name })}
        checked={props.agent.enabled}
        disabled={!writable()}
        onChange={(enabled) => persist(saveProvider("patch", id(), props.agent.kind, { enabled }, env()))}
      />
      <RowArrow />
    </SettingRow>
  );
}

function AgentCard(props: { group: AgentGroup; now: number }) {
  const several = () => props.group.accounts.length > 1;
  const update = () => props.group.accounts.flatMap((agent) => {
    const waiting = agentUpdate(env(), agent.agentId);
    return waiting ? [{ agent, waiting }] : [];
  })[0];
  return (
    <SettingCard testID={`agent-${props.group.key}`}>
      <If when={several()}>
        <SettingRow title={props.group.name} description={tn("settings.agents.accounts", props.group.accounts.length)}
          leading={<AgentLogo kind={props.group.kind} size={18} />}>
          <If when={update()}>
            {(first) => <AgentUpdateButton envId={env()} agent={first().waiting} open={() => open(first().agent)} />}
          </If>
        </SettingRow>
      </If>
      <Each of={props.group.accounts} key={(agent) => agent.agentId}>
        {(agent) => <AccountRow agent={agent()} nested={several()} now={props.now} />}
      </Each>
    </SettingCard>
  );
}

function AgentList() {
  const now = signal(Date.now());
  const checking = signal(false);
  pending().every(30_000, () => now.set(Date.now()));
  const groups = computed(() => {
    const all = agentGroups(agentsIn(env()));
    const lost = (group: AgentGroup) => group.accounts.every(missing);
    return [...all.filter((group) => !lost(group)), ...all.filter(lost)];
  });
  const checked = () => Math.max(0, ...agentsIn(env()).map((agent) => agent.checkedAt ?? 0));
  const checkAll = () => {
    checking.set(true);
    persist(refreshAgents(env()).finally(() => checking.set(false)));
  };
  return (
    <View testID="settings-page-agents">
      <SettingsHeader
        title={t("settings.page.agents")}
        trailing={
          <>
            <ControlRow height={28} place={settingsMachineChoice() ? "flow" : "headEnd"}>
              <IconButton icon="refresh" label={t("settings.agent.checkNow")} tip={{ detail: checked() ? checkedLabel(checked(), now()) : undefined }}
                busy={checking()} disabled={!writable() || checking()} onPress={checkAll} testID="providers-check-all" />
            </ControlRow>
            <SettingsScope machineTestID="providers-target" />
          </>
        }
      />
      <View class="gap-2.5 pt-5">
        <Each of={groups()} key={(group) => group.key}>
          {(group) => <AgentCard group={group()} now={now()} />}
        </Each>
        <SettingCard>
          <LinkRow entry={rows.add} testID="provider-add" disabled={!writable()} leading={<Icon name="plus" size={16} tone="3" />}
            onPress={() => openSubpage({ kind: "addAgent" })} />
        </SettingCard>
      </View>
      <AgentMaintenanceRows envId={env()}>
        <SwitchRow
          entry={rows.agentUpdateChecks}
          testID="setting-agent-update-checks"
          checked={settingsIn(env()).agentUpdateChecks}
          disabled={!hasPermission(env(), "settingsWrite")}
          save={(on) => saveMaintenance({ agentUpdateChecks: on }, env())}
        />
        <SelectRow
          entry={rows.healthInterval}
          testID="setting-health-interval"
          value={String(settingsIn(env()).healthCheckMinutes)}
          disabled={!hasPermission(env(), "settingsWrite")}
          options={[0, 1, 5, 15, 30, 60].map((n) => ({ value: String(n), label: n === 0 ? t("settings.healthIntervalOff") : tn("settings.agents.everyMinutes", n) }))}
          save={(value) => saveMaintenance({ healthCheckMinutes: Number(value) }, env())}
        />
      </AgentMaintenanceRows>
    </View>
  );
}

export function AgentsPage() {
  recheckAgents(env);
  const shown = computed(() => {
    const page = settingsSubpage();
    if (page?.kind !== "agent" && page?.kind !== "agentCommand") return [];
    const agent = agentOf(page.id, env());
    return agent ? [{ agent, command: page.kind === "agentCommand", action: page.kind === "agent" ? page.action : undefined }] : [];
  });
  const adding = () => {
    const page = settingsSubpage();
    return page?.kind === "addAgent" ? page : undefined;
  };
  return (
    <If when={adding()} else={
      <If when={shown().length > 0} else={<AgentList />}>
        <Each of={shown()} key={(page) => `${page.agent.agentId}/${page.command}`}>
          {(page) => (
            <If when={page().command} else={<AccountPage agent={page().agent} action={page().action} />}>
              <CommandPage agent={page().agent} />
            </If>
          )}
        </Each>
      </If>
    }>
      {(page) => <AddAgentPage driver={page().driver} />}
    </If>
  );
}
