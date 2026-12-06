import { signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { Row, settingText, Target } from "../rows";
import { agentSettings, refreshProvider, saveAgentSettings, type ModelTier } from "../../../store/settings";
import { source } from "../../../store/session";
import type { AgentView, ModelView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { Segmented } from "../../../ui/Segmented";
import { Select, type SelectOption } from "../../../ui/Select";
import { SettingCard, SettingGroup, SettingRow } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { SearchField, TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { persist } from "../../../shared/feedback";
import { forProvider } from "../providers/selection";
import { saveSetting } from "../save";
import { configuredModel, effortLabel, effortsFor, tierLabel, visibleModels } from "../common";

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

function modelRows(agent: AgentView) {
  return {
    default: forProvider(agent, settingText("settings.model.default", { aliases: ["settings.page.models"] })),
    effort: forProvider(agent, settingText("settings.model.effort")),
    fast: forProvider(agent, settingText("settings.model.fast")),
    speed: forProvider(agent, settingText("settings.model.speed")),
    list: forProvider(agent, settingText("settings.model.search", { aliases: ["settings.model.add", "settings.model.refresh", "settings.model.custom"] })),
  };
}

const modelEntry = (agent: AgentView, model: ModelView) => forProvider(agent, settingText("settings.model.visible", {
  scope: model.modelId,
  label: model.name,
  args: { model: model.name },
  aliases: model.custom ? ["settings.model.remove"] : [],
  keywords: [model.modelId],
}));

export function providerModelListRows(agent: AgentView) {
  return [modelRows(agent).list, ...agent.models.map((model) => modelEntry(agent, model))];
}

export function providerModelRows(agent: AgentView) {
  const entries = modelRows(agent);
  return [
    entries.default,
    ...(effortsFor(agent, configuredModel(agent, agentSettings(agent.agentId).defaultModel)).length > 0 ? [entries.effort] : []),
    ...(agent.kind === "claude" ? [entries.fast] : tiers(agent).length > 0 ? [entries.speed] : []),
    ...providerModelListRows(agent),
  ];
}

function ModelRow(props: { agent: AgentView; model: ModelView }) {
  const config = () => agentSettings(props.agent.agentId);
  const tier = (): ModelTier => props.model.hidden ? "off" : props.model.more ? "more" : "main";
  const changeTier = (tier: ModelTier) => saveSetting(saveAgentSettings(props.agent.agentId, {
    modelTiers: { [props.model.modelId]: tier },
  }));
  const favorite = () => config().favoriteModels.includes(props.model.modelId);
  const saveFavorite = () => {
    const id = props.model.modelId;
    const other = config().favoriteModels.filter((model) => model !== id);
    persist(saveAgentSettings(props.agent.agentId, { favoriteModels: favorite() ? other : [...other, id] }));
  };
  const editing = signal(false);
  const rename = (name: string) => {
    editing.set(false);
    const modelId = props.model.modelId;
    const other = config().customModelNames.filter((entry) => entry.modelId !== modelId);
    persist(saveAgentSettings(props.agent.agentId, { customModelNames: [...other, { modelId, name }] }));
  };
  const removeCustom = () =>
    saveSetting(
      saveAgentSettings(props.agent.agentId, {
        customModels: config().customModels.filter((id) => id !== props.model.modelId),
        modelTiers: { [props.model.modelId]: "main" },
        favoriteModels: config().favoriteModels.filter((id) => id !== props.model.modelId),
        modelOrder: config().modelOrder.filter((id) => id !== props.model.modelId),
      }),
    );
  return (
    <Row
      dense
      entry={modelEntry(props.agent, props.model)}
      testID={`model-${props.agent.agentId}-${props.model.modelId}`}
      editor={editing() ? (
        <View class="flex-row">
          <TextField width="full" autoFocus label={t("settings.provider.modelName")} placeholder={props.model.modelId}
            value={props.model.name} onCommit={rename} />
        </View>
      ) : undefined}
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
      <IconButton icon={favorite() ? "unpin" : "pin"} size={26} iconSize={14}
        label={favorite() ? t("settings.provider.unfavorite") : t("settings.provider.favorite")}
        disabled={source() !== "live"} onPress={saveFavorite} />
      <If when={props.model.custom}>
        <IconButton icon="rename" size={26} iconSize={14} label={t("settings.provider.modelName")} disabled={source() !== "live"} onPress={() => editing.update((open) => !open)} />
        <IconButton icon="trash" size={26} iconSize={14} label={t("settings.model.remove")} onPress={removeCustom} />
      </If>
      <Segmented
        label={t("settings.model.visible", { model: props.model.name })}
        disabled={source() !== "live"}
        value={tier()}
        options={[
          { value: "main", label: t("settings.model.main"), testID: `model-${props.agent.agentId}-${props.model.modelId}-main` },
          { value: "more", label: t("settings.model.more"), testID: `model-${props.agent.agentId}-${props.model.modelId}-more` },
          { value: "off", label: t("settings.model.off"), testID: `model-${props.agent.agentId}-${props.model.modelId}-off` },
        ]}
        onChange={(value) => changeTier(value === "more" || value === "off" ? value : "main")}
      />
    </Row>
  );
}

export function ProviderModelList(props: { agent: AgentView }) {
  const query = signal("");
  const needle = () => query().trim().toLowerCase();
  const shown = () =>
    props.agent.models.filter((model) => !needle() || model.modelId.toLowerCase().includes(needle()) || model.name.toLowerCase().includes(needle()));
  const exact = () => props.agent.models.some((model) => model.modelId.toLowerCase() === needle());
  const canAdd = () => needle().length > 0 && !exact() && !/\s/.test(query().trim());
  const older = () => {
    const pinned = agentSettings(props.agent.agentId).favoriteModels;
    return props.agent.models.filter((model) => model.legacy && !model.hidden && !model.more && !pinned.includes(model.modelId));
  };
  const newestOnly = () => persist(saveAgentSettings(props.agent.agentId, {
    modelTiers: Object.fromEntries(older().map((model) => [model.modelId, "more"])),
  }));
  const add = () => {
    if (!canAdd()) return;
    const id = query().trim();
    const config = agentSettings(props.agent.agentId);
    query.set("");
    saveSetting(saveAgentSettings(props.agent.agentId, { customModels: [...config.customModels, id] }));
  };
  return (
    <View>
      <SettingCard testID={`models-${props.agent.agentId}`}>
        <Target entry={modelRows(props.agent).list}>
          <View class="mx-3 flex-row flex-wrap items-center gap-1.5 border-t border-line-1 py-2.5">
            <SearchField
              testID={`models-${props.agent.agentId}-search`}
              placeholder={t("settings.model.search")}
              value={query()}
              onChange={(value) => query.set(value)}
              onSubmit={add}
            />
            <Button label={t("settings.model.newestOnly")} variant="outline" testID="models-newest-only" disabled={!older().length || source() !== "live"} onPress={newestOnly} />
            <IconButton icon="refresh" size={26} iconSize={14} label={t("settings.model.refresh")} onPress={() => persist(refreshProvider(props.agent.agentId))} />
          </View>
        </Target>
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

export function ProviderDefaults(props: { agent: AgentView; basic?: boolean; children?: JSX.Element }) {
  const id = () => props.agent.agentId;
  const config = () => agentSettings(id());
  const currentModel = () => configuredModel(props.agent, config().defaultModel);
  const live = () => source() === "live";
  const isClaude = () => props.agent.kind === "claude";
  const tierList = () => tiers(props.agent);
  const entries = () => modelRows(props.agent);
  return (
    <>
      <SettingGroup label={t("settings.group.newChats")}>
        <Row entry={entries().default}>
          <Select
            testID={`agent-${id()}-default-model`}
            label={t("settings.model.default")}
            value={config().defaultModel}
            disabled={!live()}
            options={modelOptions(props.agent, config().defaultModel)}
            onChange={(value) => saveSetting(saveAgentSettings(id(), { defaultModel: value }))}
          />
        </Row>
        <If when={effortsFor(props.agent, currentModel()).length > 0}>
          <Row entry={entries().effort}>
            <Select
              testID={`agent-${id()}-default-effort`}
              label={t("settings.model.effort")}
              value={config().defaultEffort}
              disabled={!live()}
              options={effortOptions(props.agent, currentModel())}
              onChange={(value) => saveSetting(saveAgentSettings(id(), { defaultEffort: value }))}
            />
          </Row>
        </If>
        <If when={!props.basic && isClaude()}>
          <Row entry={entries().fast} effect={t("settings.effect.nextTurn")}>
            <Switch
              testID={`agent-${id()}-fast`}
              label={t("settings.model.fast")}
              checked={config().serviceTier === FAST}
              disabled={!live()}
              onChange={(checked) => saveSetting(saveAgentSettings(id(), { serviceTier: checked ? FAST : "" }))}
            />
          </Row>
        </If>
        <If when={!props.basic && !isClaude() && tierList().length > 0}>
          <Row entry={entries().speed} effect={t("settings.effect.nextTurn")}>
            <Select
              testID={`agent-${id()}-tier`}
              label={t("settings.model.speed")}
              value={config().serviceTier}
              disabled={!live()}
              options={[
                { value: "", label: t("settings.model.standard") },
                ...tierList().map((tier) => ({ value: tier.id, label: tierLabel(tier.id, tier.name) })),
              ]}
              onChange={(value) => saveSetting(saveAgentSettings(id(), { serviceTier: value }))}
            />
          </Row>
        </If>
        {props.children}
      </SettingGroup>
    </>
  );
}
