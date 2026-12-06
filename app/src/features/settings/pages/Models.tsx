import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Row, settingText, Target } from "../rows";
import { agentSettings, refreshProvider, saveAgentSettings, source, type AgentView, type ModelView } from "../../../store/client";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { Select, type SelectOption } from "../../../ui/Select";
import { SettingCard, SettingGroup, SettingRow } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { SearchField, TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { persist } from "../../shell/feedback";
import { forProvider } from "../providers/selection";
import { saveSetting } from "../save";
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

export function providerModelRows(agent: AgentView) {
  const entries = modelRows(agent);
  return [
    entries.default,
    ...(effortsFor(agent, agentSettings(agent.agentId).defaultModel).length > 0 ? [entries.effort] : []),
    ...(agent.kind === "claude" ? [entries.fast] : tiers(agent).length > 0 ? [entries.speed] : []),
    entries.list,
    ...agent.models.map((model) => modelEntry(agent, model)),
  ];
}

function ModelRow(props: { agent: AgentView; model: ModelView }) {
  const config = () => agentSettings(props.agent.agentId);
  const setHidden = (hidden: boolean) => {
    const others = config().hiddenModels.filter((id) => id !== props.model.modelId);
    saveSetting(saveAgentSettings(props.agent.agentId, { hiddenModels: hidden ? [...others, props.model.modelId] : others }));
  };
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
  const move = (direction: number) => {
    const ids = props.agent.models.map((model) => model.modelId);
    const from = ids.indexOf(props.model.modelId);
    const to = from + direction;
    if (!canMove(direction)) return;
    const next = ids[to]!;
    ids[to] = props.model.modelId;
    ids[from] = next;
    persist(saveAgentSettings(props.agent.agentId, { modelOrder: ids }));
  };
  const canMove = (direction: number) => {
    const models = props.agent.models;
    const other = models[models.findIndex((model) => model.modelId === props.model.modelId) + direction];
    return other && (favorite() ? config().favoriteModels.includes(other.modelId) :
      !config().favoriteModels.includes(other.modelId) && other.hidden === props.model.hidden);
  };
  const removeCustom = () =>
    saveSetting(
      saveAgentSettings(props.agent.agentId, {
        customModels: config().customModels.filter((id) => id !== props.model.modelId),
        hiddenModels: config().hiddenModels.filter((id) => id !== props.model.modelId),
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
      <If when={canMove(-1)}>
        <IconButton icon="arrow-up" size={26} iconSize={14} label={t("settings.provider.modelUp")} disabled={source() !== "live"} onPress={() => move(-1)} />
      </If>
      <If when={canMove(1)}>
        <IconButton icon="arrow-down" size={26} iconSize={14} label={t("settings.provider.modelDown")} disabled={source() !== "live"} onPress={() => move(1)} />
      </If>
      <If when={props.model.custom}>
        <IconButton icon="rename" size={26} iconSize={14} label={t("settings.provider.modelName")} disabled={source() !== "live"} onPress={() => editing.update((open) => !open)} />
        <IconButton icon="trash" size={26} iconSize={14} label={t("settings.model.remove")} onPress={removeCustom} />
      </If>
      <Switch
        label={t("settings.model.visible", { model: props.model.name })}
        checked={!props.model.hidden}
        disabled={source() !== "live"}
        onChange={(checked) => setHidden(!checked)}
        testID={`model-${props.agent.agentId}-${props.model.modelId}-visible`}
      />
    </Row>
  );
}

function ModelList(props: { agent: AgentView }) {
  const query = signal("");
  const needle = () => query().trim().toLowerCase();
  const shown = () =>
    props.agent.models.filter((model) => !needle() || model.modelId.toLowerCase().includes(needle()) || model.name.toLowerCase().includes(needle()));
  const exact = () => props.agent.models.some((model) => model.modelId.toLowerCase() === needle());
  const canAdd = () => needle().length > 0 && !exact() && !/\s/.test(query().trim());
  const builtIn = () => props.agent.models.filter((model) => !model.custom);
  const allHidden = () => builtIn().every((model) => model.hidden);
  const toggleBuiltIn = () => {
    const ids = builtIn().map((model) => model.modelId);
    const keep = agentSettings(props.agent.agentId).hiddenModels.filter((id) => !ids.includes(id));
    persist(saveAgentSettings(props.agent.agentId, { hiddenModels: allHidden() ? keep : [...keep, ...ids] }));
  };
  const add = () => {
    if (!canAdd()) return;
    const id = query().trim();
    const config = agentSettings(props.agent.agentId);
    query.set("");
    saveSetting(saveAgentSettings(props.agent.agentId, { customModels: [...config.customModels, id] }));
  };
  return (
    <View class="pt-2.5">
      <SettingCard testID={`models-${props.agent.agentId}`}>
        <Target entry={modelRows(props.agent).list}>
          <View class="mx-3 flex-row items-center gap-1.5 border-t border-line-1 py-2.5">
            <SearchField
              testID={`models-${props.agent.agentId}-search`}
              placeholder={t("settings.model.search")}
              value={query()}
              onChange={(value) => query.set(value)}
              onSubmit={add}
            />
            <IconButton icon="refresh" size={26} iconSize={14} label={t("settings.model.refresh")} onPress={() => persist(refreshProvider(props.agent.agentId))} />
          </View>
        </Target>
        <If when={builtIn().length > 0}>
          <SettingRow dense title={t("settings.provider.discoveredModels")}>
            <Button variant="outline" disabled={source() !== "live"}
              label={allHidden() ? t("settings.provider.enableAllModels") : t("settings.provider.disableAllModels")}
              onPress={toggleBuiltIn} />
          </SettingRow>
        </If>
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

export function ProviderModels(props: { agent: AgentView }) {
  const id = () => props.agent.agentId;
  const config = () => agentSettings(id());
  const live = () => source() === "live";
  const isClaude = () => props.agent.kind === "claude";
  const tierList = () => tiers(props.agent);
  const entries = () => modelRows(props.agent);
  return (
    <View testID={`agent-models-${id()}`}>
      <SettingGroup label={t("settings.page.models")}>
        <Row entry={entries().default} description={t("settings.model.defaultHint")}>
          <Select
            testID={`agent-${id()}-default-model`}
            label={t("settings.model.default")}
            value={config().defaultModel}
            disabled={!live()}
            options={modelOptions(props.agent, config().defaultModel)}
            onChange={(value) => saveSetting(saveAgentSettings(id(), { defaultModel: value }))}
          />
        </Row>
        <If when={effortsFor(props.agent, config().defaultModel).length > 0}>
          <Row entry={entries().effort} description={t("settings.model.effortHint")}>
            <Select
              testID={`agent-${id()}-default-effort`}
              label={t("settings.model.effort")}
              value={config().defaultEffort}
              disabled={!live()}
              options={effortOptions(props.agent, config().defaultModel)}
              onChange={(value) => saveSetting(saveAgentSettings(id(), { defaultEffort: value }))}
            />
          </Row>
        </If>
        <If when={isClaude()}>
          <Row entry={entries().fast} effect={t("settings.effect.nextTurn")} description={t("settings.model.fastHint")}>
            <Switch
              testID={`agent-${id()}-fast`}
              label={t("settings.model.fast")}
              checked={config().serviceTier === FAST}
              disabled={!live()}
              onChange={(checked) => saveSetting(saveAgentSettings(id(), { serviceTier: checked ? FAST : "" }))}
            />
          </Row>
        </If>
        <If when={!isClaude() && tierList().length > 0}>
          <Row entry={entries().speed} effect={t("settings.effect.nextTurn")} description={t("settings.model.speedHint")}>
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
      </SettingGroup>
      <ModelList agent={props.agent} />
    </View>
  );
}
