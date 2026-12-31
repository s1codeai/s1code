import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Row, SelectRow, settingText, Target } from "../rows";
import { agentSettings, saveAgentSettings, type ModelTier } from "../../../store/settings";
import { hasPermission } from "../../../store/session";
import { settingsTarget as env } from "../../environments/target";
import type { AgentView, ModelView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { Checkbox } from "../../../ui/Checkbox";
import { Select, type SelectOption } from "../../../ui/Select";
import { RowEnd, SettingGroup, SettingRow, SettingRows } from "../../../ui/Setting";
import { settingCell } from "../../../ui/styles";
import { SearchField, TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { persist } from "../../../shared/feedback";
import { forProvider } from "./selection";
import { initialFocusIndex, targetRow } from "../navigation";
import { VirtualRows } from "../../../ui/VirtualRows";
import { SkeletonRows } from "../../../ui/Skeleton";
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
    list: forProvider(agent, settingText("settings.model.search", { aliases: ["settings.model.add", "settings.model.custom"] })),
  };
}

const modelEntry = (agent: AgentView, model: ModelView) => forProvider(agent, settingText("settings.model.visible", {
  scope: model.modelId,
  label: displayModelName(model),
  args: { model: displayModelName(model) },
  aliases: model.custom ? ["settings.model.remove"] : [],
  keywords: [model.modelId],
}));


export function providerModelRows(agent: AgentView) {
  const entries = modelRows(agent);
  return [
    entries.default,
    ...(effortOptions(agent, configuredModel(agent, agentSettings(agent.agentId, env()).defaultModel)).options.length ? [entries.effort] : []),
    entries.list,
    ...agent.models.map((model) => modelEntry(agent, model)),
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
  const testID = () => `model-${props.agent.agentId}-${props.model.modelId}`;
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
      testID={testID()}
      leading={
        <Checkbox testID={`${testID()}-shown`} label={t("settings.model.visible", { model: displayModelName(props.model) })}
          checked={tier() === "main"} disabled={!hasPermission(env(), "providersManage")} onChange={(shown) => changeTier(shown ? "main" : "off")} />
      }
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
      <If when={tier() !== "main"}>
        <Select<ModelTier>
          testID={`${testID()}-tier`}
          label={t("settings.agents.modelPlace", { model: displayModelName(props.model) })}
          disabled={!hasPermission(env(), "providersManage")}
          value={tier()}
          options={[
            { value: "off", label: t("settings.agents.modelHidden") },
            { value: "more", label: t("settings.agents.modelMore") },
          ]}
          onChange={changeTier}
        />
      </If>
      <RowEnd>
        <If when={props.model.custom}>
          <IconButton icon="rename" label={t("settings.provider.modelName")} disabled={!hasPermission(env(), "providersManage")} onPress={() => editing.update((open) => !open)} />
          <IconButton icon="trash" label={t("settings.model.remove")} disabled={!hasPermission(env(), "providersManage")} onPress={removeCustom} />
        </If>
        <IconButton icon={favoriteIcon(favorite())}
          label={favorite() ? t("settings.provider.unfavorite") : t("settings.provider.favorite")}
          disabled={!hasPermission(env(), "providersManage")} onPress={saveFavorite} />
      </RowEnd>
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
  const add = () => {
    if (!canAdd()) return;
    const id = query().trim();
    const config = agentSettings(props.agent.agentId, env());
    query.set("");
    persist(saveAgentSettings(props.agent.agentId, { customModels: [...config.customModels, id] }, env()));
  };
  const asking = () => props.agent.status === "checking" || props.agent.probePending;
  const shownCount = () => t("settings.agents.modelCount", {
    shown: props.agent.models.filter((model) => !model.hidden && !model.more).length, total: props.agent.models.length,
  });
  return (
      <SettingGroup label={t("settings.page.models")} testID={`models-${props.agent.agentId}`}
        trailing={props.agent.models.length ? <Txt size="small" tone="4" tabular>{shownCount()}</Txt> : undefined}>
        <Target entry={modelRows(props.agent).list}>
          <View class={`flex-row pb-1.5 pt-2.5 ${settingCell}`}>
            <SearchField
              testID={`models-${props.agent.agentId}-search`}
              placeholder={t("settings.model.search")}
              value={query()}
              onChange={(value) => query.set(value)}
              onSubmit={add}
            />
          </View>
        </Target>
        <SettingRows>
          <VirtualRows each={shown()} keyExtractor={model => model.modelId} estimatedItemSize={57} initialScrollIndex={initial()}>
            {(model) => <ModelRow agent={props.agent} model={model()} />}
          </VirtualRows>
        </SettingRows>
        <If when={canAdd()}>
          <SettingRow dense title={t("settings.model.addAs", { model: query().trim() })}>
            <Button variant="outline" icon="plus" label={t("settings.model.add")} onPress={add} testID={`models-${props.agent.agentId}-add`} />
          </SettingRow>
        </If>
        <If when={props.agent.models.length === 0 && !canAdd()}>
          <If when={!asking()} else={<SkeletonRows look="setting" count={4} label={t("settings.status.checking")} testID={`models-${props.agent.agentId}-loading`} />}>
            <SettingRow dense title={t("settings.model.empty")} description={t("settings.model.emptyHint")} />
          </If>
        </If>
      </SettingGroup>
  );
}

export function ProviderDefaults(props: { agent: AgentView }) {
  const id = () => props.agent.agentId;
  const config = () => agentSettings(id(), env());
  const currentModel = () => configuredModel(props.agent, config().defaultModel);
  const levels = computed(() => effortOptions(props.agent, currentModel()));
  const entries = () => modelRows(props.agent);
  return (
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
      </SettingGroup>
  );
}
