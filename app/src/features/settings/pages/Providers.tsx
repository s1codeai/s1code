import { AgentMaintenanceRows, FleetUpdateButton } from "../../updates/SettingsUpdates";
import { computed, signal, View } from "nsh";
import { groupBy } from "../../../lib/collections";
import { pending } from "../../../lib/timers";
import { t } from "nsh/i18n";
import { tn } from "../../../i18n/format";
import {
  agentSettings,
  refreshAgents,
  refreshProvider,
  removeProvider,
  saveAgentSettings,
  saveMaintenance,
  saveProvider,
} from "../../../store/settings";
import { agentOf, agentsIn, hasPermission, settingsIn } from "../../../store/session";
import { settingsTarget as env } from "../../environments/target";
import { SettingsScope, settingsMachineChoice } from "../SettingsScope";
import type { AgentSettingsView, AgentView } from "../../../store/types";
import { AgentLogo } from "../../../ui/AgentLogo";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { Menu, MenuIconTrigger, MenuItem } from "../../../ui/Menu";
import { SettingBlock, SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { confirmAndRun } from "../../../shared/confirm";
import { persist } from "../../../shared/feedback";
import { configuredModel, modelFamilyName, modelOf, modelVariant } from "../../../store/models";
import { effortLabel } from "../../../shared/models";
import { targetRow } from "../navigation";
import { SelectRow, settingText, SwitchRow, Target, type SettingEntry } from "../rows";
import { AddProvider } from "../providers/AddProvider";
import { EnvironmentEditor } from "../providers/EnvironmentEditor";
import { ProviderLogin, supportsLogin } from "../providers/Login";
import { ProviderBreadcrumb } from "../providers/ProviderBreadcrumb";
import { SettingDisclosure } from "../SettingDisclosure";
import { configHomes, driverName, runtimeEntries, RuntimeFields, type RuntimeEntries } from "../providers/runtime";
import { addProvider, forProvider, providerPage, selectProvider, showProviders, type ProviderAction } from "../providers/selection";
import { ProviderStatus } from "../providers/ProviderStatus";
import { checkedLabel, providerChecking, providerVersion } from "../providers/status";
import { ProviderDefaults, ProviderModelList, providerModelListRows, providerModelRows } from "../providers/Models";


const rows = {
  add: settingText("settings.provider.add"),
  healthInterval: settingText("settings.healthInterval", { aliases: ["settings.group.health"] }),
  agentUpdateChecks: settingText("settings.agentUpdateChecks", { aliases: ["updates.everything"] }),
};

function providerRows(agent: AgentView) {
  const runtime: RuntimeEntries = Object.fromEntries(Object.entries(runtimeEntries(agent.kind)).map(([field, entry]) => [field, forProvider(agent, entry)]));
  return {
    provider: forProvider(agent, settingText("settings.agent.enabled", { label: agent.name, args: { agent: agent.name } })),
    account: forProvider(agent, settingText("settings.provider.account", {
      aliases: ["settings.agent.checkNow", "settings.provider.switchAccount", "settings.provider.signIn"],
    })),
    displayName: forProvider(agent, settingText("settings.provider.displayName")),
    runtime,
    autoCompact: forProvider(agent, settingText("context.autoCompact")),
    env: forProvider(agent, settingText("settings.agent.env", { aliases: ["settings.agent.addVar"] })),
  };
}

export const providersRows = () => [
  ...agentsIn(env()).flatMap((agent) => {
    const entries = providerRows(agent);
    return [
      entries.provider,
      entries.account,
      entries.displayName,
      ...Object.values(entries.runtime),
      ...(agent.capabilities.autoCompact ? [entries.autoCompact] : []),
      entries.env,
      ...providerModelRows(agent),
    ];
  }),
  { ...rows.add, open: addProvider },
  { ...rows.healthInterval, open: showProviders },
  { ...rows.agentUpdateChecks, open: showProviders },
];

const groups = [
  { id: "attention", label: () => t("settings.provider.attention"), count: (n: number) => tn("settings.provider.attentionCount", n) },
  { id: "checking", label: () => t("settings.provider.checking"), count: (n: number) => t("settings.provider.checkingCount", { n }) },
  { id: "ready", label: () => t("settings.provider.ready"), count: (n: number) => t("settings.provider.readyCount", { n }) },
  { id: "off", label: () => t("settings.provider.off"), count: (n: number) => t("settings.provider.offCount", { n }) },
] as const;

function providerGroup(agent: AgentView): typeof groups[number]["id"] {
  if (!agent.enabled) return "off";
  if (providerChecking(agent)) return "checking";
  if (agent.health) {
    return agent.health.state === "ready" || (agent.health.message === "signInUnchecked" && agent.models.length > 0)
      ? "ready" : "attention";
  }
  return agent.status === "ready" ? "ready" : "attention";
}

function defaultLabel(agent: AgentView): string {
  const config = agentSettings(agent.agentId, env());
  const model = configuredModel(agent, config.defaultModel);
  const selected = modelOf(agent, model);
  if (!selected) return t("settings.model.agentDefault");
  const effort = modelVariant(selected)?.level ?? (selected.efforts.includes(config.defaultEffort) ? config.defaultEffort : selected.defaultEffort);
  return [modelFamilyName(selected), effort && effortLabel(effort, selected)].filter(Boolean).join(" · ");
}

function ProviderRow(props: { agent: AgentView }) {
  const id = () => props.agent.agentId;
  const action = (): ProviderAction | undefined => {
    if (providerGroup(props.agent) !== "attention") return;
    if (props.agent.health?.authStatus === "unauthenticated" && supportsLogin(props.agent.kind)) return "signIn";
    if (props.agent.status === "notInstalled" && !props.agent.health?.installed) return "locate";
  };
  return (
    <SettingRow
      testID={`provider-row-${id()}`}
      title={props.agent.name}
      leading={<AgentLogo kind={props.agent.kind} size={18} />}
      detail={props.agent.enabled ? <ProviderStatus agent={props.agent} /> : undefined}
      onPress={() => selectProvider(id())}
    >
      <If when={providerGroup(props.agent) === "ready"}>
        <View class="mr-1.5 max-w-[192px]"><Txt size="small" tone="3" lines={1}>{defaultLabel(props.agent)}</Txt></View>
      </If>
      <If when={action()}>
        {(fix) => <Button label={fix() === "signIn" ? t("settings.provider.signIn") : t("settings.provider.locate")} variant="outline"
          disabled={!hasPermission(env(), "providersManage")} onPress={() => {
            selectProvider(id(), fix());
            if (fix() === "locate") {
              const runtime = providerRows(props.agent).runtime;
              const field = props.agent.health?.message === "shadowHomeInvalid" ? runtime.shadowHomePath : runtime.binaryPath;
              if (field) targetRow.set(field.id);
            }
          }} testID={`provider-fix-${id()}`} />}
      </If>
      <Switch
        testID={`provider-toggle-${id()}`}
        label={t("settings.agent.enabled", { agent: props.agent.name })}
        checked={props.agent.enabled}
        disabled={!hasPermission(env(), "providersManage")}
        onChange={(enabled) => persist(saveProvider("patch", id(), props.agent.kind, { enabled }, env()))}
      />
    </SettingRow>
  );
}

function Detail(props: { agent: AgentView; action?: ProviderAction }) {
  const id = () => props.agent.agentId;
  const config = () => agentSettings(id(), env());
  const rename = signal(false);
  const signingIn = signal(props.action === "signIn");
  const patch = (change: Partial<AgentSettingsView>) => saveProvider("patch", id(), props.agent.kind, change, env());
  const save = (change: Partial<AgentSettingsView>) => persist(patch(change));
  const entries = () => providerRows(props.agent);
  const reveal = (entries: SettingEntry[]) => entries.some((entry) => targetRow() === entry.id);
  const loginReady = () => props.agent.enabled && !!props.agent.health?.installed;
  const verb = () => props.agent.health?.authStatus === "authenticated" ? t("settings.provider.switchAccount") : t("settings.provider.signIn");
  const remove = async () => {
    const name = props.agent.name;
    await confirmAndRun({
      title: t("settings.provider.remove"),
      target: { icon: "terminal", name },
      body: t("settings.provider.removeHint"),
      action: t("settings.provider.remove"),
      destructive: true,
    }, async () => {
      const result = await removeProvider(id(), env());
      if (result.ok) showProviders();
      return result;
    });
  };
  const modelSummary = () => {
    const models = props.agent.models;
    return t("settings.model.tierSummary", {
      main: models.filter((model) => !model.hidden && !model.more).length,
      more: models.filter((model) => model.more).length,
      off: models.filter((model) => model.hidden).length,
    });
  };
  const runtimeSummary = () => [
    config().binaryPath || props.agent.command,
    config().homeDir || configHomes[props.agent.kind]?.[1],
    config().shadowHomePath,
    config().launchArgs,
  ].filter(Boolean).join(" · ");
  return (
    <View testID={`provider-detail-${id()}`}>
      <ProviderBreadcrumb title={props.agent.name} back={showProviders}
        machine={settingsMachineChoice() ? <SettingsScope bare machineTestID="providers-target" onMachineChange={showProviders} /> : undefined} />
      <Target entry={entries().provider}>
        <View class="min-h-14 flex-row items-center gap-3 pt-1">
          <View class="size-10 shrink-0 items-center justify-center rounded-(--radius-card) bg-surface-1">
            <AgentLogo kind={props.agent.kind} size={18} />
          </View>
          <Target entry={entries().displayName}>
            <View class="min-w-0 flex-1">
              <If when={rename()} else={
                <View class="flex-row items-center gap-1">
                  <Txt size="heading" weight="medium" shrink lines={1}>{props.agent.name}</Txt>
                  <IconButton icon="rename" label={t("settings.provider.displayName")} disabled={!hasPermission(env(), "providersManage")} onPress={() => rename.set(true)} testID="provider-rename" />
                </View>
              }>
                <View class="flex-row items-center gap-1">
                  <TextField width="full" autoFocus label={t("settings.provider.displayName")} placeholder={driverName(props.agent.kind)}
                    value={props.agent.name} disabled={!hasPermission(env(), "providersManage")} onCommit={(displayName) => { save({ displayName }); rename.set(false); }}
                    testID="provider-display-name" />
                  <Button label={t("common.close")} onPress={() => rename.set(false)} />
                </View>
              </If>
              <Txt size="code" tone="4" lines={1}>{[id(), props.agent.version && providerVersion(props.agent.version)].filter(Boolean).join(" · ")}</Txt>
            </View>
          </Target>
          <Switch
            testID={`provider-enabled-${id()}`}
            label={t("settings.agent.enabled", { agent: props.agent.name })}
            checked={props.agent.enabled}
            disabled={!hasPermission(env(), "providersManage")}
            onChange={(enabled) => persist(patch({ enabled }))}
          />
          <If when={props.agent.removable}>
            <Menu label={t("settings.provider.actions")} align="end" trigger={<MenuIconTrigger icon="more" size={26} iconSize={14} label={t("settings.provider.actions")} testID="provider-menu" />}>
              <MenuItem icon="trash" label={t("settings.provider.remove")} disabled={!hasPermission(env(), "providersManage")} onSelect={() => void remove()} testID="provider-remove" />
            </Menu>
          </If>
        </View>
      </Target>
      <SettingGroup label={t("settings.provider.account")}>
        <Target entry={entries().account}>
          <SettingRow title={t("settings.provider.account")} editor={<ProviderStatus agent={props.agent} detail />}>
            <Button variant="outline" icon="refresh" label={t("settings.agent.checkNow")}
              busy={props.agent.probePending} disabled={!hasPermission(env(), "providersManage") || !props.agent.enabled || props.agent.probePending}
              onPress={() => persist(refreshProvider(id(), env()))} testID="provider-check-now" />
            <If when={loginReady() && supportsLogin(props.agent.kind) && !signingIn()}>
              <Button variant="outline" icon="terminal" label={verb()} disabled={!hasPermission(env(), "providersManage")}
                onPress={() => signingIn.set(true)} testID="provider-sign-in" />
            </If>
          </SettingRow>
        </Target>
        <If when={loginReady() && (signingIn() || !supportsLogin(props.agent.kind))}>
          <SettingBlock>
            <ProviderLogin id={id()} kind={props.agent.kind} label={verb()} autoStart={signingIn()} onClose={() => signingIn.set(false)} />
          </SettingBlock>
        </If>
      </SettingGroup>
      <AgentMaintenanceRows envId={env()} agentId={id()} />
      <ProviderDefaults agent={props.agent}>
        <If when={props.agent.capabilities.autoCompact}>
          <SwitchRow
            entry={entries().autoCompact}
            description={t("settings.agent.autoCompactHint")}
            testID={`provider-${id()}-auto-compact`}
            checked={config().autoCompact}
            disabled={!hasPermission(env(), "providersManage")}
            save={(checked) => saveAgentSettings(id(), { autoCompact: checked }, env())}
          />
        </If>
      </ProviderDefaults>
      <SettingGroup>
        <SettingDisclosure title={t("settings.page.models")} detail={modelSummary()} testID="provider-models" targeted={targetRow() !== null && reveal(providerModelListRows(props.agent))}>
          <ProviderModelList agent={props.agent} />
        </SettingDisclosure>
        <SettingDisclosure title={t("settings.provider.runtime")} detail={runtimeSummary()} testID="provider-runtime"
          targeted={props.action === "locate" || reveal(Object.values(entries().runtime))}>
          <SettingBlock>
            <View class="gap-3">
              <RuntimeFields kind={props.agent.kind} config={config()} disabled={!hasPermission(env(), "providersManage")} id={`provider-${id()}`}
                entries={entries().runtime} onChange={(field, value) => save({ [field]: value })} />
              <Txt size="small" tone="4">{t("settings.effect.runtime")}</Txt>
            </View>
          </SettingBlock>
        </SettingDisclosure>
        <SettingDisclosure title={t("settings.agent.env")} detail={t("settings.provider.variableCount", { n: config().env.length })}
          testID="provider-environment" targeted={reveal([entries().env])}>
          <Target entry={entries().env}>
            <SettingBlock>
              <EnvironmentEditor values={config().env} disabled={!hasPermission(env(), "providersManage")} save={(env) => save({ env })} />
            </SettingBlock>
          </Target>
        </SettingDisclosure>
      </SettingGroup>
    </View>
  );
}

function Overview() {
  const now = signal(Date.now());
  const checking = signal(false);
  pending().every(30_000, () => now.set(Date.now()));
  const populated = computed(() => {
    const byStatus = groupBy(agentsIn(env()), providerGroup);
    return groups.map(group => ({ ...group, agents: byStatus.get(group.id) ?? [] })).filter(group => group.agents.length);
  });
  const summary = () => {
    const groups = populated();
    return ["ready", "attention", "checking", "off"].flatMap((id) => {
      const group = groups.find((entry) => entry.id === id);
      return group ? [group.count(group.agents.length)] : [];
    }).join(" · ");
  };
  const checkLabel = () => {
    const checked = Math.max(0, ...agentsIn(env()).map((agent) => agent.checkedAt ?? 0));
    if (!checked) return t("settings.agent.checkNow");
    return checkedLabel(checked, now());
  };
  const checkAll = () => {
    checking.set(true);
    persist(refreshAgents(env()).finally(() => checking.set(false)));
  };
  return (
    <>
      <SettingsHeader
        title={t("settings.page.providers")}
        titleTrailing={<SettingsScope machineTestID="providers-target" onMachineChange={showProviders} />}
        description={summary()}
        trailing={
          <>
            <Button variant="outline" icon="refresh" label={checkLabel()} busy={checking()} disabled={!hasPermission(env(), "providersManage") || checking()}
              onPress={checkAll} testID="providers-check-all" />
            <FleetUpdateButton providerEnv={env()} />
            <Button variant="solid" icon="plus" label={t("settings.model.add")} disabled={!hasPermission(env(), "providersManage")} onPress={addProvider} testID="provider-add" />
          </>
        }
      />
      <AgentMaintenanceRows envId={env()} />
      <Each of={populated()} key={(group) => group.id}>
        {(group) => (
          <View testID={`providers-group-${group().id}`}>
            <SettingGroup label={group().label()}>
              <Each of={group().agents} key={(agent) => agent.agentId}>
                {(agent) => <ProviderRow agent={agent()} />}
              </Each>
            </SettingGroup>
          </View>
        )}
      </Each>
    </>
  );
}

function HealthInterval() {
  return (
    <SettingGroup label={t("settings.group.health")}>
      <SelectRow
        entry={rows.healthInterval}
        testID="setting-health-interval"
        value={String(settingsIn(env()).healthCheckMinutes)}
        disabled={!hasPermission(env(), "settingsWrite")}
        options={[0, 1, 5, 15, 30, 60].map((n) => ({ value: String(n), label: n === 0 ? t("settings.healthIntervalOff") : t("settings.minutes", { n }) }))}
        save={(value) => saveMaintenance({ healthCheckMinutes: Number(value) }, env())}
      />
      <SwitchRow
        entry={rows.agentUpdateChecks}
        description={t("settings.agentUpdateChecksHint")}
        testID="setting-agent-update-checks"
        checked={settingsIn(env()).agentUpdateChecks}
        disabled={!hasPermission(env(), "settingsWrite")}
        save={(checked) => saveMaintenance({ agentUpdateChecks: checked }, env())}
      />
    </SettingGroup>
  );
}

export function ProvidersPage() {
  const detail = () => {
    const page = providerPage();
    if (page.type !== "detail") return [];
    const agent = agentOf(page.id, env());
    return agent ? [{ agent, action: page.action }] : [];
  };
  const inline = () => !agentsIn(env()).length && providerPage().type !== "add" && targetRow() !== rows.healthInterval.id;
  return (
    <View testID="settings-page-providers">
      <If when={providerPage().type === "add" || inline()} else={
        <If when={detail().length > 0} else={<><Overview /><HealthInterval /></>}>
          <Each of={detail()} key={(page) => page.agent.agentId}>
            {(page) => <Detail agent={page().agent} action={page().action} />}
          </Each>
        </If>
      }>
        <Target entry={rows.add}>
          <AddProvider inline={inline()} begin={addProvider} close={showProviders} created={selectProvider} />
        </Target>
        <If when={inline()}><HealthInterval /></If>
      </If>
    </View>
  );
}
