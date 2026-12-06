import { effect, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { agentSettings, agents, refreshAgents, refreshProvider, removeProvider, saveAgentSettings, saveMaintenance, saveProvider, settings, source, type AgentSettingsView, type AgentView } from "../../../store/client";
import { AgentLogo } from "../../../ui/AgentLogo";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { isWide } from "../../../ui/layout";
import { ListItem } from "../../../ui/ListItem";
import { Select } from "../../../ui/Select";
import { SettingBlock, SettingGroup, SettingRow } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { askConfirm } from "../../shell/confirm";
import { persist } from "../../shell/feedback";
import { AddProvider } from "../providers/AddProvider";
import { EnvironmentEditor } from "../providers/EnvironmentEditor";
import { ProviderLogin, supportsLogin } from "../providers/Login";
import { driverName, RuntimeFields } from "../providers/runtime";
import { ProviderStatus, providerVersion } from "../providers/status";
import { ProviderModels } from "./Models";

const selectedId = signal("");
export const selectProvider = (id: string) => selectedId.set(id);
const live = () => source() === "live";

function Version(props: { value?: string | null }) {
  return (
    <If when={props.value}>
      {(value) => <Txt size="code" tone="4" lines={1}>{providerVersion(value())}</Txt>}
    </If>
  );
}

function ProviderRow(props: { agent: AgentView; selected: boolean }) {
  return (
    <View class="flex-row items-center gap-2 pr-2">
      <View class="min-w-0 flex-1">
        <ListItem
          testID={`provider-row-${props.agent.agentId}`}
          label={props.agent.name}
          leading={<AgentLogo kind={props.agent.kind} size={18} />}
          caption={<Version value={props.agent.version} />}
          description={<ProviderStatus agent={props.agent} />}
          selected={props.selected}
          onPress={() => selectProvider(props.agent.agentId)}
        />
      </View>
      <Switch
        testID={`provider-enabled-${props.agent.agentId}`}
        label={t("settings.agent.enabled", { agent: props.agent.name })}
        checked={props.agent.enabled}
        disabled={!live()}
        onChange={(enabled) => persist(saveProvider("patch", props.agent.agentId, props.agent.kind, { enabled }))}
      />
    </View>
  );
}

function Detail(props: { agent: AgentView }) {
  const config = () => agentSettings(props.agent.agentId);
  const checking = signal(false);
  const save = (change: Partial<AgentSettingsView>) => persist(saveProvider("patch", props.agent.agentId, props.agent.kind, change));
  const check = () => {
    checking.set(true);
    persist(refreshProvider(props.agent.agentId).finally(() => checking.set(false)));
  };
  const remove = async () => {
    const { agentId, name } = props.agent;
    if (await askConfirm({
      title: t("settings.provider.remove"),
      target: { icon: "terminal", name },
      body: t("settings.provider.removeHint"),
      action: t("settings.provider.remove"),
      destructive: true,
    })) persist(removeProvider(agentId));
  };
  return (
    <View class="min-w-0 flex-1" testID={`provider-detail-${props.agent.agentId}`}>
      <View class="flex-row items-center gap-2 px-2">
        <AgentLogo kind={props.agent.kind} size={18} />
        <Txt size="title" weight="medium" shrink lines={1}>{props.agent.name}</Txt>
        <Version value={props.agent.version} />
      </View>
      <SettingGroup label={t("settings.agent.status")}>
        <SettingRow title={t("settings.agent.status")} editor={<ProviderStatus agent={props.agent} detail />}>
          <Button variant="outline" icon="refresh" label={t("settings.agent.checkNow")} busy={checking()} disabled={!live() || !props.agent.enabled}
            onPress={check} testID="provider-check-now" />
        </SettingRow>
        <If when={live() && props.agent.enabled && supportsLogin(props.agent.kind) && props.agent.health?.installed && props.agent.health.authStatus !== "authenticated"}>
          <SettingBlock><ProviderLogin id={props.agent.agentId} kind={props.agent.kind} /></SettingBlock>
        </If>
      </SettingGroup>
      <SettingGroup>
        <SettingBlock>
          <View class="gap-1.5">
            <Txt>{t("settings.provider.displayName")}</Txt>
            <View class="flex-row">
              <TextField width="full" label={t("settings.provider.displayName")} placeholder={driverName(props.agent.kind)}
                value={config().displayName} disabled={!live()} onCommit={(displayName) => save({ displayName })} testID="provider-display-name" />
            </View>
          </View>
        </SettingBlock>
      </SettingGroup>
      <SettingGroup label={t("settings.provider.runtime")}>
        <SettingBlock>
          <RuntimeFields kind={props.agent.kind} config={config()} disabled={!live()} id={`provider-${props.agent.agentId}`}
            onChange={(field, value) => save({ [field]: value })} />
        </SettingBlock>
        <If when={props.agent.capabilities.autoCompact}>
          <SettingRow title={t("context.autoCompact")} description={t("settings.agent.autoCompactHint")}>
            <Switch
              testID={`provider-${props.agent.agentId}-auto-compact`}
              label={t("context.autoCompact")}
              checked={config().autoCompact}
              disabled={!live()}
              onChange={(checked) => persist(saveAgentSettings(props.agent.agentId, { autoCompact: checked }))}
            />
          </SettingRow>
        </If>
      </SettingGroup>
      <SettingGroup label={t("settings.agent.env")}>
        <SettingBlock>
          <EnvironmentEditor values={config().env} disabled={!live()} save={(env) => save({ env })} />
        </SettingBlock>
      </SettingGroup>
      <ProviderModels agent={props.agent} />
      <If when={props.agent.removable}>
        <View class="mt-5 flex-row justify-end">
          <Button variant="outline" icon="trash" label={t("settings.provider.remove")} disabled={!live()} onPress={() => void remove()} testID="provider-remove" />
        </View>
      </If>
    </View>
  );
}

export function ProvidersPage() {
  const selected = () => {
    const agent = agents().find((entry) => entry.agentId === selectedId()) ?? agents()[0];
    return agent ? [agent] : [];
  };
  const checking = signal(false);
  const adding = signal(false);
  const now = signal(Date.now());
  effect(() => {
    const clock = setInterval(() => now.set(Date.now()), 30_000);
    return () => clearInterval(clock);
  });
  const lastCheck = () => Math.max(0, ...agents().map((agent) => agent.checkedAt ?? 0));
  const checkLabel = () => {
    if (!lastCheck()) return t("settings.agent.checkNow");
    const minutes = Math.floor((now() - lastCheck()) / 60_000);
    return minutes < 1 ? t("settings.provider.checkedNow") : t("settings.provider.checkedMinutes", { n: minutes });
  };
  const checkAll = () => {
    checking.set(true);
    persist(refreshAgents().finally(() => checking.set(false)));
  };
  return (
    <View testID="settings-page-providers">
      <View class="mb-5 flex-row flex-wrap items-center gap-2 px-2">
        <Txt size="heading" weight="medium" grow>{t("settings.page.providers")}</Txt>
        <IconButton icon="plus" label={t("settings.provider.add")} disabled={!live()} onPress={() => adding.set(true)} testID="provider-add" />
        <Button variant="outline" icon="refresh"
          label={checkLabel()}
          busy={checking()} disabled={!live()} onPress={checkAll} testID="providers-check-all" />
      </View>
      <View class="gap-4" classList={{ "flex-row items-start": isWide() }}>
        <View class="shrink-0 gap-1 rounded-(--radius-card) border border-line-1 bg-surface-1 p-1"
          classList={{ "w-[300px]": isWide(), "w-full": !isWide() }}>
          <Each of={agents()} key={(agent) => agent.agentId}>
            {(agent) => <ProviderRow agent={agent()} selected={selected()[0]?.agentId === agent().agentId} />}
          </Each>
          <ListItem icon="plus" label={t("settings.provider.add")} disabled={!live()} onPress={() => adding.set(true)} testID="provider-add-row" />
        </View>
        <Each of={selected()} key={(agent) => agent.agentId}>
          {(agent) => <Detail agent={agent()} />}
        </Each>
      </View>
      <SettingGroup label={t("settings.group.health")}>
        <SettingRow title={t("settings.healthInterval")} description={t("settings.healthIntervalHint")}>
          <Select
            testID="setting-health-interval"
            label={t("settings.healthInterval")}
            value={String(settings().healthCheckMinutes)}
            disabled={!live()}
            options={[0, 1, 5, 15, 30, 60].map((n) => ({ value: String(n), label: n === 0 ? t("settings.healthIntervalOff") : t("settings.minutes", { n }) }))}
            onChange={(value) => persist(saveMaintenance({ healthCheckMinutes: Number(value) }))}
          />
        </SettingRow>
      </SettingGroup>
      <If when={adding()}><AddProvider close={() => adding.set(false)} created={selectProvider} /></If>
    </View>
  );
}
