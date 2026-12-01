import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { agentSettings, agents, refreshAgents, saveAgentSettings, source, type AgentView, type ModelView } from "../../../store/client";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { Select, type SelectOption } from "../../../ui/Select";
import { SettingCard, SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { SearchField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { persist } from "../../shell/feedback";
import { effortLabel, effortsFor, tierLabel, visibleModels } from "../common";

const FAST = "fast";

function tiers(agent: AgentView): { id: string; name: string }[] {
  const seen = new Map<string, string>();
  for (const model of agent.models) for (const tier of model.serviceTiers) if (!seen.has(tier.id)) seen.set(tier.id, tier.name);
  return [...seen].map(([id, name]) => ({ id, name }));
}

function modelOptions(agent: AgentView, current: string): SelectOption[] {
  const list: SelectOption[] = [{ value: "", label: t("settings.model.agentDefault") }];
  for (const model of visibleModels(agent)) list.push({ value: model.modelId, label: model.name });
  if (current && !list.some((option) => option.value === current)) list.push({ value: current, label: current });
  return list;
}

function effortOptions(agent: AgentView, model: string): SelectOption[] {
  const efforts = effortsFor(agent, model);
  return [{ value: "", label: t("settings.model.agentDefault") }, ...efforts.map((effort) => ({ value: effort, label: effortLabel(effort) }))];
}

function ModelRow(props: { agent: AgentView; model: ModelView }) {
  const config = () => agentSettings(props.agent.agentId);
  const setHidden = (hidden: boolean) => {
    const others = config().hiddenModels.filter((id) => id !== props.model.modelId);
    persist(saveAgentSettings(props.agent.agentId, { hiddenModels: hidden ? [...others, props.model.modelId] : others }));
  };
  const removeCustom = () =>
    persist(
      saveAgentSettings(props.agent.agentId, {
        customModels: config().customModels.filter((id) => id !== props.model.modelId),
        hiddenModels: config().hiddenModels.filter((id) => id !== props.model.modelId),
      }),
    );
  return (
    <SettingRow
      dense
      title={props.model.name}
      testID={`model-${props.agent.agentId}-${props.model.modelId}`}
      detail={
        <If
          when={props.model.custom}
          else={
            <If when={props.model.name.toLowerCase() !== props.model.modelId.toLowerCase()}>
              <Txt size="code" tone="4" lines={1}>
                {props.model.modelId}
              </Txt>
            </If>
          }
        >
          <Txt size="small" tone="4">
            {t("settings.model.custom")}
          </Txt>
        </If>
      }
    >
      <If when={props.model.custom}>
        <IconButton icon="trash" size={26} iconSize={14} label={t("settings.model.remove")} onPress={removeCustom} />
      </If>
      <Switch
        label={t("settings.model.visible", { model: props.model.name })}
        checked={!props.model.hidden}
        disabled={source() !== "live"}
        onChange={(checked) => setHidden(!checked)}
        testID={`model-${props.agent.agentId}-${props.model.modelId}-visible`}
      />
    </SettingRow>
  );
}

function ModelList(props: { agent: AgentView }) {
  const query = signal("");
  const needle = () => query().trim().toLowerCase();
  const shown = () =>
    props.agent.models.filter((model) => !needle() || model.modelId.toLowerCase().includes(needle()) || model.name.toLowerCase().includes(needle()));
  const exact = () => props.agent.models.some((model) => model.modelId.toLowerCase() === needle());
  const canAdd = () => needle().length > 0 && !exact() && !/\s/.test(query().trim());
  const add = () => {
    if (!canAdd()) return;
    const id = query().trim();
    const config = agentSettings(props.agent.agentId);
    query.set("");
    persist(saveAgentSettings(props.agent.agentId, { customModels: [...config.customModels, id] }));
  };
  return (
    <View class="pt-2.5">
      <SettingCard testID={`models-${props.agent.agentId}`}>
        <View class="mx-3 flex-row items-center gap-1.5 border-t border-line-1 py-2.5">
          <SearchField
            testID={`models-${props.agent.agentId}-search`}
            placeholder={t("settings.model.search")}
            value={query()}
            onChange={(value) => query.set(value)}
            onSubmit={add}
          />
          <IconButton icon="refresh" size={26} iconSize={14} label={t("settings.model.refresh")} onPress={() => persist(refreshAgents())} />
        </View>
        <Each of={shown()} key={(model) => model.modelId}>
          {(model) => <ModelRow agent={props.agent} model={model()} />}
        </Each>
        <If when={canAdd()}>
          <SettingRow dense title={t("settings.model.addAs", { model: query().trim() })}>
            <Button variant="outline" icon="plus" label={t("settings.model.add")} onPress={add} testID={`models-${props.agent.agentId}-add`} />
          </SettingRow>
        </If>
        <If when={props.agent.models.length === 0 && !canAdd()}>
          <SettingRow dense title={t("settings.model.empty")} description={t("settings.model.emptyHint")} />
        </If>
      </SettingCard>
    </View>
  );
}

function AgentModels(props: { agent: AgentView }) {
  const id = () => props.agent.agentId;
  const config = () => agentSettings(id());
  const live = () => source() === "live";
  const isClaude = () => props.agent.kind === "claude";
  const tierList = () => tiers(props.agent);
  return (
    <View testID={`agent-models-${id()}`}>
      <SettingGroup label={props.agent.name}>
        <SettingRow title={t("settings.model.default")} description={t("settings.model.defaultHint")}>
          <Select
            testID={`agent-${id()}-default-model`}
            label={t("settings.model.default")}
            value={config().defaultModel}
            disabled={!live()}
            options={modelOptions(props.agent, config().defaultModel)}
            onChange={(value) => persist(saveAgentSettings(id(), { defaultModel: value }))}
          />
        </SettingRow>
        <If when={effortsFor(props.agent, config().defaultModel).length > 0}>
          <SettingRow title={t("settings.model.effort")} description={t("settings.model.effortHint")}>
            <Select
              testID={`agent-${id()}-default-effort`}
              label={t("settings.model.effort")}
              value={config().defaultEffort}
              disabled={!live()}
              options={effortOptions(props.agent, config().defaultModel)}
              onChange={(value) => persist(saveAgentSettings(id(), { defaultEffort: value }))}
            />
          </SettingRow>
        </If>
        <If when={isClaude()}>
          <SettingRow title={t("settings.model.fast")} description={t("settings.model.fastHint")}>
            <Switch
              testID={`agent-${id()}-fast`}
              label={t("settings.model.fast")}
              checked={config().serviceTier === FAST}
              disabled={!live()}
              onChange={(checked) => persist(saveAgentSettings(id(), { serviceTier: checked ? FAST : "" }))}
            />
          </SettingRow>
        </If>
        <If when={!isClaude() && tierList().length > 0}>
          <SettingRow title={t("settings.model.speed")} description={t("settings.model.speedHint")}>
            <Select
              testID={`agent-${id()}-tier`}
              label={t("settings.model.speed")}
              value={config().serviceTier}
              disabled={!live()}
              options={[
                { value: "", label: t("settings.model.standard") },
                ...tierList().map((tier) => ({ value: tier.id, label: tierLabel(tier.id, tier.name) })),
              ]}
              onChange={(value) => persist(saveAgentSettings(id(), { serviceTier: value }))}
            />
          </SettingRow>
        </If>
      </SettingGroup>
      <ModelList agent={props.agent} />
    </View>
  );
}

export function ModelsPage() {
  const enabled = () => agents().filter((agent) => agent.enabled);
  return (
    <View testID="settings-page-models">
      <SettingsHeader title={t("settings.page.models")} description={t("settings.modelsHint")} />
      <If
        when={enabled().length > 0}
        else={
          <View class="pt-6">
            <SettingCard>
              <SettingRow title={t("settings.agent.none")} description={t("settings.agent.noneHint")} />
            </SettingCard>
          </View>
        }
      >
        <Each of={enabled()} key={(agent) => agent.agentId}>
          {(agent) => <AgentModels agent={agent()} />}
        </Each>
      </If>
    </View>
  );
}
