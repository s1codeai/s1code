import { keymap, Scroll, signal, View } from "nsh";
import { Button as BaseButton, Input as BaseInput, Popover } from "nsh/base";
import { t } from "nsh/i18n";
import { agentSettings, agents, saveAgentSettings, type AgentView, type ModelView } from "../../store/client";
import { Icon } from "../../ui/Icon";
import { Kbd } from "../../ui/Kbd";
import { isNarrow } from "../../ui/layout";
import { Menu, MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { effortLabel, effortsFor, modelName, persist, tierLabel, visibleModels } from "../settings/common";
import { permissionHint, permissionLabel, permissionModes } from "./permission";

export type ModelPickerProps = {
  agentId: string | undefined;
  model: string;
  effort: string;
  permission: string;
  agentLocked: boolean;
  testID: string;
  onAgent?: (agentId: string) => void;
  onModel: (model: string, effort: string) => void;
  onPermission: (mode: string) => void;
};

function findAgent(id: string | undefined): AgentView | undefined {
  return agents().find((agent) => agent.agentId === id);
}

function monogram(agent: AgentView): string {
  const words = agent.name.split(/\s+/).filter((word) => word.length > 0);
  if (words.length > 1) return (words[0][0] + words[1][0]).toUpperCase();
  return agent.name.slice(0, 2).toUpperCase();
}

function normalized(agent: AgentView | undefined, model: string, effort: string): string {
  const allowed = effortsFor(agent, model);
  return effort && allowed.includes(effort) ? effort : "";
}

export function pickerName(agent: AgentView | undefined, agentId: string | undefined, model: string): string {
  return model ? modelName(agent, model) : (agent?.name ?? agentId ?? t("new.noAgents"));
}

function PickerTrigger(props: { name: string; effort: string; testID: string }) {
  return (
    <View
      testID={props.testID}
      class="group h-6 max-w-[240px] shrink flex-row items-center gap-1 rounded-full pl-2 pr-1.5 transition-colors duration-100 hover:bg-surface-2 aria-expanded:bg-surface-3"
    >
      <Txt tone="2" lines={1} shrink>
        {props.name}
      </Txt>
      <If when={props.effort}>
        {(effort) => <Txt tone="3">{effort()}</Txt>}
      </If>
      <Icon name="chevron-down" size={12} tone="3" />
    </View>
  );
}

function Rail(props: { prefix: string; focus: string | undefined; locked: boolean; current: string | undefined; onFocus: (id: string) => void }) {
  return (
    <View class="w-12 shrink-0 items-center gap-1 border-r border-line-1 py-2">
      <Each of={agents().filter((agent) => agent.enabled)} key={(agent) => agent.agentId}>
        {(agent) => {
          const disabled = () => !agent().available || (props.locked && agent().agentId !== props.current);
          return (
            <BaseButton
              testID={`${props.prefix}-${agent().agentId}`}
              accessibilityLabel={agent().name}
              selected={props.focus === agent().agentId}
              disabled={disabled()}
              tooltip={<Tip label={agent().name} detail={props.locked && agent().agentId !== props.current ? t("agent.switchNote") : undefined} placement="right" />}
              onPress={() => props.onFocus(agent().agentId)}
              class="group size-8 items-center justify-center rounded-lg hover:bg-surface-2 selected:bg-surface-3 disabled:opacity-35"
            >
              <Txt size="small" weight="semibold" tone="3" hoverTone="1">
                {monogram(agent())}
              </Txt>
            </BaseButton>
          );
        }}
      </Each>
    </View>
  );
}

function ModelRow(props: { label: string; checked: boolean; shortcut?: string; testID?: string; onPress: () => void }) {
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.label}
      selected={props.checked}
      onPress={props.onPress}
      class="group h-8 w-full shrink-0 flex-row items-center gap-2 rounded-(--radius-row) px-2.5 hover:bg-surface-2 selected:bg-surface-2"
    >
      <Txt grow lines={1}>
        {props.label}
      </Txt>
      <If when={props.checked}>
        <Icon name="check" size={12} tone="2" />
      </If>
      <If when={props.shortcut}>{(keys) => <Kbd keys={keys()} />}</If>
    </BaseButton>
  );
}

function EffortRow(props: { label: string; note?: string; checked: boolean; testID?: string; onPress: () => void }) {
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.label}
      selected={props.checked}
      onPress={props.onPress}
      class="group h-8 w-full shrink-0 flex-row items-center gap-2 rounded-(--radius-row) px-2.5 hover:bg-surface-2"
    >
      <Txt grow lines={1}>
        {props.label}
      </Txt>
      <If when={props.note}>
        {(note) => (
          <Txt size="small" tone="4">
            {note()}
          </Txt>
        )}
      </If>
      <If when={props.checked}>
        <Icon name="check" size={12} tone="1" />
      </If>
    </BaseButton>
  );
}

function SpeedToggle(props: { agent: AgentView; model: ModelView | undefined }) {
  const tiers = () => props.model?.serviceTiers ?? [];
  const current = () => agentSettings(props.agent.agentId).serviceTier;
  const options = () => [{ id: "", name: t("picker.standard") }, ...tiers()];
  return (
    <If when={tiers().length > 0}>
      <View class="shrink-0 flex-row gap-0.5 rounded-lg bg-surface-2 p-0.5" testID="picker-speed">
        <Each of={options()} key={(option) => option.id}>
          {(option) => (
            <BaseButton
              accessibilityLabel={option().name}
              selected={current() === option().id}
              onPress={() => persist(saveAgentSettings(props.agent.agentId, { serviceTier: option().id }))}
              class="group h-6 flex-row items-center gap-1 rounded-md border border-transparent px-2.5 selected:border-line-1 selected:bg-raised selected:shadow-sm"
            >
              <If when={option().id === "fast"}>
                <Icon name="zap" size={12} tone="3" hoverTone="1" />
              </If>
              <Txt size="small" tone="3" hoverTone="1">
                {option().id ? tierLabel(option().id, option().name) : option().name}
              </Txt>
            </BaseButton>
          )}
        </Each>
      </View>
    </If>
  );
}

function PermissionTrigger(props: { mode: string }) {
  return (
    <View testID="permission-menu" class="group h-7 flex-row items-center gap-1.5 rounded-full px-2.5 hover:bg-surface-2 aria-expanded:bg-surface-2">
      <Icon name="shield" size={14} tone="3" hoverTone="1" />
      <Txt size="small" tone="3" hoverTone="1">
        {permissionLabel(props.mode)}
      </Txt>
      <Icon name="chevron-down" size={12} tone="4" />
    </View>
  );
}

function PermissionMenu(props: { mode: string; onChoose: (mode: string) => void }) {
  return (
    <Menu label={t("composer.permission")} align="end" placement="top" width="wide" trigger={<PermissionTrigger mode={props.mode} />}>
      <Each of={[...permissionModes]}>
        {(option) => (
          <MenuItem
            testID={`permission-${option()}`}
            checkable
            checked={props.mode === option()}
            label={permissionLabel(option())}
            description={permissionHint(option())}
            onSelect={() => props.onChoose(option())}
          />
        )}
      </Each>
      <MenuSeparator />
      <MenuNote text={t("permission.inheritNote")} />
    </Menu>
  );
}

function PickerBody(props: ModelPickerProps & { close: () => void }) {
  const focus = signal<string | undefined>(props.agentId);
  const query = signal("");
  const agent = () => findAgent(focus());
  const sameAgent = () => focus() === props.agentId;
  const model = () => (sameAgent() ? props.model : agentSettings(focus() ?? "").defaultModel);
  const effort = () => (sameAgent() ? props.effort : agentSettings(focus() ?? "").defaultEffort);
  const list = () => {
    const needle = query().trim().toLowerCase();
    const all = visibleModels(agent());
    return needle ? all.filter((entry) => entry.name.toLowerCase().includes(needle) || entry.modelId.toLowerCase().includes(needle)) : all;
  };
  const chosenModel = () => agent()?.models.find((entry) => entry.modelId === model());
  const efforts = () => effortsFor(agent(), model());
  const focusAgent = (id: string) => {
    focus.set(id);
    query.set("");
    if (id !== props.agentId) props.onAgent?.(id);
  };
  const pick = (next: string) => {
    if (!sameAgent()) props.onAgent?.(focus() ?? "");
    props.onModel(next, normalized(agent(), next, effort()));
  };
  for (let index = 1; index <= 9; index += 1) {
    keymap.bind(`mod+${index}`, () => {
      const entry = list()[index - 1];
      if (entry) pick(entry.modelId);
    });
  }
  return (
    <View class="flex-col" classList={{ "w-[560px] h-[352px]": !isNarrow(), "w-[340px] h-[420px]": isNarrow() }}>
      <View class="min-h-0 flex-1 flex-row">
        <Rail prefix={props.testID.replace(/-menu$/, "")} focus={focus()} current={props.agentId} locked={props.agentLocked} onFocus={focusAgent} />
        <View class="min-w-0 flex-1 flex-col">
          <View class="mx-2.5 mt-2 h-9 shrink-0 flex-row items-center gap-2 border-b border-line-1 px-1">
            <Icon name="search" size={14} tone="4" />
            <BaseInput
              testID="picker-search"
              value={query()}
              placeholder={t("picker.search")}
              accessibilityLabel={t("picker.search")}
              autoFocus
              autoCorrect={false}
              submitBehavior="submit"
              onChange={({ value }) => query.set(value)}
              onSubmit={() => {
                const first = list()[0];
                if (first) pick(first.modelId);
              }}
              class="h-full min-w-0 flex-1 text-[13px] text-fg-1 placeholder:text-fg-4 caret-fg-1"
            />
          </View>
          <Scroll class="min-h-0 flex-1" contentClass="gap-0.5 px-1.5 py-1.5">
            <ModelRow testID="model-default" label={t("settings.model.agentDefault")} checked={!model()} onPress={() => pick("")} />
            <Each of={list()} key={(entry) => entry.modelId}>
              {(entry) => (
                <ModelRow
                  testID={`model-${entry().modelId}`}
                  label={entry().name}
                  checked={model() === entry().modelId}
                  shortcut={list().indexOf(entry()) < 9 && !isNarrow() ? `mod+${list().indexOf(entry()) + 1}` : undefined}
                  onPress={() => pick(entry().modelId)}
                />
              )}
            </Each>
            <If when={list().length === 0 && query().length > 0}>
              <View class="h-8 justify-center px-2.5">
                <Txt tone="4">{t("picker.noMatch")}</Txt>
              </View>
            </If>
          </Scroll>
        </View>
        <If when={!isNarrow()}>
          <View class="w-[184px] shrink-0 border-l border-line-1 px-1.5 py-2">
            <View class="mx-1 mb-1 h-9 flex-row items-center gap-2 border-b border-line-1 px-1">
              <Txt tone="3" grow>
                {t("settings.model.effort")}
              </Txt>
              <Txt size="small" tone="4" lines={1} shrink>
                {model() ? modelName(agent(), model()) : ""}
              </Txt>
            </View>
            <If
              when={efforts().length > 0}
              else={
                <View class="px-2.5 pt-1.5">
                  <Txt size="small" tone="4">
                    {t("picker.noEffort")}
                  </Txt>
                </View>
              }
            >
              <EffortRow
                testID="effort-default"
                label={t("settings.model.agentDefault")}
                checked={!effort()}
                onPress={() => {
                  props.onModel(model(), "");
                  props.close();
                }}
              />
              <Each of={efforts()}>
                {(entry) => (
                  <EffortRow
                    testID={`effort-${entry()}`}
                    label={effortLabel(entry())}
                    note={chosenModel()?.defaultEffort === entry() ? t("picker.default") : undefined}
                    checked={effort() === entry()}
                    onPress={() => {
                      if (!sameAgent()) props.onAgent?.(focus() ?? "");
                      props.onModel(model(), entry());
                      props.close();
                    }}
                  />
                )}
              </Each>
            </If>
          </View>
        </If>
      </View>
      <View class="h-11 shrink-0 flex-row items-center gap-2 border-t border-line-1 px-2">
        <If when={agent()}>{(current) => <SpeedToggle agent={current()} model={chosenModel()} />}</If>
        <View class="flex-1" />
        <PermissionMenu mode={props.permission} onChoose={props.onPermission} />
      </View>
    </View>
  );
}

export function ModelPicker(props: ModelPickerProps) {
  const open = signal(false);
  return (
    <Popover
      open={open()}
      onOpenChange={(event) => open.set(event.open)}
      placement="top"
      align="end"
      offset={8}
      trigger={
        <PickerTrigger
          testID={props.testID}
          name={pickerName(findAgent(props.agentId), props.agentId, props.model)}
          effort={props.effort ? effortLabel(props.effort) : ""}
        />
      }
      popupClass="overflow-hidden rounded-(--radius-menu) border border-line-1 bg-raised shadow-lg transition-all duration-100"
      popupStartingClass="opacity-0 translate-y-1"
      popupEndingClass="opacity-0"
    >
      <PickerBody {...props} close={() => open.set(false)} />
    </Popover>
  );
}
