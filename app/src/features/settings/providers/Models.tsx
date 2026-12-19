import { computed, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { Row, SelectRow, settingText, Target } from "../rows";
import { agentSettings, refreshProvider, saveAgentSettings, type ModelTier } from "../../../store/settings";
import { hasPermission } from "../../../store/session";
import { settingsTarget as env } from "../../environments/target";
import type { AgentView, ModelView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { Segmented } from "../../../ui/Segmented";
import type { SelectOption } from "../../../ui/Select";
import { SettingCard, SettingGroup, SettingRow } from "../../../ui/Setting";
import { SearchField, TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { persist } from "../../../shared/feedback";
import { forProvider } from "./selection";
import { initialFocusIndex, targetRow } from "../navigation";
import { VirtualRows } from "../../../ui/VirtualRows";
import { configuredModel, displayModelName, effortsFor, modelOf, visibleModels } from "../../../store/models";
import { favoriteIcon } from "../favoriteIcon";
import { effortLabel } from "../../../shared/models";
import { defaultVariant, modelFamily, includesModel, modelChoices } from "../../composer/modelChoices";

function modelOptions(agent: AgentView, current: string): SelectOption[] {
  const list: SelectOption[] = [{ value: "", label: t("settings.model.agentDefault") }];
  const models = visibleModels(agent);
  for (const choice of modelChoices(models)) {
    list.push({ value: includesModel(choice, current) ? current : defaultVariant(choice), label: choice.name });
  }
  if (current && !list.some((option) => option.value === current)) list.push({ value: current, label: current });
  return list;
}

function effortOptions(agent: AgentView, model: string) {
  const selected = modelOf(agent, model);
  const variants = modelFamily(visibleModels(agent), selected)?.variants ?? [];
  if (variants.length) return {
    byModel: true,
    options: variants.map(({ modelId, level }) => ({ value: modelId, label: effortLabel(level) })),
  };
  const options = selected?.efforts.length ? [
    { value: "", label: t("settings.model.agentDefault") },
    ...selected.efforts.map((effort) => ({ value: effort, label: effortLabel(effort, selected) })),
  ] : [];
  return { byModel: false, options };
}

function modelRows(agent: AgentView) {
  return {
    default: forProvider(agent, settingText("settings.model.default", { aliases: ["settings.page.models"] })),
    effort: forProvider(agent, settingText("settings.model.effort")),
    list: forProvider(agent, settingText("settings.model.search", { aliases: ["settings.model.add", "settings.model.refresh", "settings.model.custom"] })),
  };
}

const modelEntry = (agent: AgentView, model: ModelView) => forProvider(agent, settingText("settings.model.visible", {
  scope: model.modelId,
  label: displayModelName(model),
  args: { model: displayModelName(model) },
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
    ...(effortOptions(agent, configuredModel(agent, agentSettings(agent.agentId, env()).defaultModel)).options.length ? [entries.effort] : []),
    ...providerModelListRows(agent),
  ];
}

function ModelRow(props: { agent: AgentView; model: ModelView }) {
  const config = () => agentSettings(props.agent.agentId, env());
  const tier = (): ModelTier => {
    if (props.model.hidden) return "off";
    return props.model.more ? "more" : "main";
  };
  const changeTier = (tier: ModelTier) => persist(saveAgentSettings(props.agent.agentId, {
    modelTiers: { [props.model.modelId]: tier },
  }, env()));
  const favorite = () => config().favoriteModels.includes(props.model.modelId);
  const saveFavorite = () => persist(saveAgentSettings(props.agent.agentId, {
    modelFavorite: { modelId: props.model.modelId, favorite: !favorite() },
  }, env()));
  const editing = signal(false);
  const rename = (name: string) => {
    editing.set(false);
    const modelId = props.model.modelId;
    const other = config().customModelNames.filter((entry) => entry.modelId !== modelId);
    persist(saveAgentSettings(props.agent.agentId, { customModelNames: [...other, { modelId, name }] }, env()));
  };
  const removeCustom = () =>
    persist(
      saveAgentSettings(props.agent.agentId, {
        customModels: config().customModels.filter((id) => id !== props.model.modelId),
        modelTiers: { [props.model.modelId]: "main" },
        modelFavorite: { modelId: props.model.modelId, favorite: false },
        modelOrder: config().modelOrder.filter((id) => id !== props.model.modelId),
      }, env()),
    );
  return (
    <Row
      dense
      entry={modelEntry(props.agent, props.model)}
      testID={`model-${props.agent.agentId}-${props.model.modelId}`}
      editor={editing() ? (
        <View class="flex-row">
          <TextField width="full" autoFocus label={t("settings.provider.modelName")} placeholder={props.model.modelId}
            value={props.model.name} disabled={!hasPermission(env(), "providersManage")} onCommit={rename} />
        </View>
      ) : undefined}
      detail={
        <If
          when={props.model.custom}
          else={
            <If when={displayModelName(props.model).toLowerCase() !== props.model.modelId.toLowerCase()}>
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
      <IconButton icon={favoriteIcon(favorite())} size={26} iconSize={14}
        label={favorite() ? t("settings.provider.unfavorite") : t("settings.provider.favorite")}
        disabled={!hasPermission(env(), "providersManage")} onPress={saveFavorite} />
      <If when={props.model.custom}>
        <IconButton icon="rename" size={26} iconSize={14} label={t("settings.provider.modelName")} disabled={!hasPermission(env(), "providersManage")} onPress={() => editing.update((open) => !open)} />
        <IconButton icon="trash" size={26} iconSize={14} label={t("settings.model.remove")} disabled={!hasPermission(env(), "providersManage")} onPress={removeCustom} />
      </If>
      <Segmented
        label={t("settings.model.visible", { model: displayModelName(props.model) })}
        disabled={!hasPermission(env(), "providersManage")}
        value={tier()}
        options={[
          { value: "main", label: t("settings.model.main"), testID: `model-${props.agent.agentId}-${props.model.modelId}-main` },
          { value: "more", label: t("settings.model.more"), testID: `model-${props.agent.agentId}-${props.model.modelId}-more` },
          { value: "off", label: t("settings.model.off"), testID: `model-${props.agent.agentId}-${props.model.modelId}-off` },
        ]}
        onChange={changeTier}
      />
    </Row>
  );
}

export function ProviderModelList(props: { agent: AgentView }) {
  const query = signal("");
  const needle = computed(() => query().trim().toLowerCase());
  const shown = computed(() => {
    const term = needle();
    return term ? props.agent.models.filter(model => model.modelId.toLowerCase().includes(term) || displayModelName(model).toLowerCase().includes(term)) : props.agent.models;
  });
  const initial = () => initialFocusIndex(shown(), targetRow(), model => modelEntry(props.agent, model).id);
  const exact = () => shown().some(model => model.modelId.toLowerCase() === needle());
  const canAdd = () => hasPermission(env(), "providersManage") && needle().length > 0 && !exact() && !/\s/.test(query().trim());
  const older = computed(() => {
    const pinned = new Set(agentSettings(props.agent.agentId, env()).favoriteModels);
    return props.agent.models.filter(model => model.legacy && !model.hidden && !model.more && !pinned.has(model.modelId));
  });
  const newestOnly = () => persist(saveAgentSettings(props.agent.agentId, {
    modelTiers: Object.fromEntries(older().map((model) => [model.modelId, "more"])),
  }, env()));
  const add = () => {
    if (!canAdd()) return;
    const id = query().trim();
    const config = agentSettings(props.agent.agentId, env());
    query.set("");
    persist(saveAgentSettings(props.agent.agentId, { customModels: [...config.customModels, id] }, env()));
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
            <Button label={t("settings.model.newestOnly")} variant="outline" testID="models-newest-only" disabled={!older().length || !hasPermission(env(), "providersManage")} onPress={newestOnly} />
            <IconButton icon="refresh" size={26} iconSize={14} label={t("settings.model.refresh")} disabled={!hasPermission(env(), "providersManage")} onPress={() => persist(refreshProvider(props.agent.agentId, env()))} />
          </View>
        </Target>
        <VirtualRows each={shown()} keyExtractor={model => model.modelId} estimatedItemSize={57} initialScrollIndex={initial()}>
          {(model) => <ModelRow agent={props.agent} model={model()} />}
        </VirtualRows>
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

export function ProviderDefaults(props: { agent: AgentView; children?: JSX.Element }) {
  const id = () => props.agent.agentId;
  const config = () => agentSettings(id(), env());
  const currentModel = () => configuredModel(props.agent, config().defaultModel);
  const levels = computed(() => effortOptions(props.agent, currentModel()));
  const entries = () => modelRows(props.agent);
  return (
    <>
      <SettingGroup label={t("settings.group.newChats")}>
        <SelectRow
          entry={entries().default}
          testID={`agent-${id()}-default-model`}
          value={config().defaultModel}
          disabled={!hasPermission(env(), "providersManage")}
          options={modelOptions(props.agent, config().defaultModel)}
          save={(value) => {
            const levels = effortsFor(props.agent, configuredModel(props.agent, value));
            const clear = config().defaultEffort && !levels.includes(config().defaultEffort);
            return saveAgentSettings(id(), { defaultModel: value, ...(clear ? { defaultEffort: "" } : {}) }, env());
          }}
        />
        <If when={levels().options.length > 0}>
          <SelectRow
            entry={entries().effort}
            testID={`agent-${id()}-default-effort`}
            value={levels().byModel ? currentModel() : config().defaultEffort}
            disabled={!hasPermission(env(), "providersManage")}
            options={levels().options}
            save={(value) => saveAgentSettings(id(), levels().byModel
              ? { defaultModel: value, defaultEffort: "" } : { defaultEffort: value }, env())}
          />
        </If>
        {props.children}
      </SettingGroup>
    </>
  );
}
