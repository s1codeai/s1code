import { computed, keymap, Scroll, signal, type Signal, View } from "nsh";
import { t } from "nsh/i18n";
import { agentSettings, saveAgentSettings } from "../../store/settings";
import type { AgentView, ModelView, PermissionMode } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { Icon } from "../../ui/Icon";
import { isNarrow } from "../../ui/layout";
import { Menu, MenuItem, MenuNote, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { PickerHeader, PickerNote, PickerRow, RailTile } from "./PickerParts";
import { Pressable } from "../../ui/Pressable";
import { Popover } from "../../ui/Popover";
import { Segmented } from "../../ui/Segmented";
import { SearchField } from "../../ui/TextField";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { configuredModel, defaultEffortOf, effortsFor, modelName, modelOf, visibleModels } from "../../store/models";
import { effortLabel, tierLabel } from "../../shared/models";
import { persist } from "../../shared/feedback";
import { familyName, modelChoices, type ModelChoice } from "./modelChoices";
import { permissionHint, permissionLabel, permissionModes } from "./permission";

export type ModelPickerProps = {
  open?: Signal<boolean>;
  catalog: AgentView[];
  agentId: string | undefined;
  model: string;
  effort: string;
  permission: PermissionMode;
  permissionCeiling?: PermissionMode;
  agentLockReason?: string;
  switchingContext?: boolean;
  testID: string;
  agentTestID: string;
  onChoose: (agentId: string, model: string, effort: string) => void;
  onPermission: (mode: PermissionMode) => void;
};

const featuredScenarios = new Set(["import-stream", "parser-guardrails", "report-polish", "diagnostic-refactor", "compatibility-spike"]);

function pickerName(agent: AgentView | undefined, agentId: string | undefined, model: string): string {
  if (!model) return agent?.name ?? agentId ?? t("new.noAgents");
  return familyName(agent?.models ?? [], model) ?? modelName(agent, model);
}

function effectiveModel(agent: AgentView | undefined, explicit: string): string {
  if (explicit || !agent) return explicit;
  return configuredModel(agent, agentSettings(agent.agentId).defaultModel);
}

function effectiveEffort(agent: AgentView | undefined, model: string, explicit: string): string {
  const variant = modelChoices(agent?.models ?? [])
    .flatMap((choice) => choice.variants)
    .find((entry) => entry.modelId === model);
  if (variant) return variant.level;
  const supported = effortsFor(agent, model);
  if (!supported.length) return "";
  if (explicit && supported.includes(explicit)) return explicit;
  return defaultEffortOf(agent, model);
}

function reasoningLabel(level: string, model: ModelView | undefined): string {
  const name = model?.effortNames?.find((entry) => entry.id === level)?.name;
  if (name) return name;
  if (level === "default") return t("picker.default");
  if (level === "off") return t("effort.off");
  return effortLabel(level);
}

function fastTier(agent: AgentView | undefined, model: string): boolean {
  if (!agent) return false;
  const tier = agentSettings(agent.agentId).serviceTier;
  return !!tier && !!modelOf(agent, model)?.serviceTiers.some((entry) => entry.id === tier);
}

function Rail(props: { catalog: AgentView[]; prefix: string; focus: string | undefined; lockReason?: string; switchingContext?: boolean; current: string | undefined; onFocus: (id: string) => void }) {
  const available = () => props.catalog.filter((agent) => agent.enabled);
  const showNames = () => !isNarrow() && new Set(available().map((agent) => agent.kind)).size < available().length;
  return (
    <Scroll class="shrink-0 border-r border-line-1" classList={{ "w-12": !showNames(), "w-[152px]": showNames() }} contentClass="gap-1 py-2">
      <Each of={available()} key={(agent) => agent.agentId}>
        {(agent) => {
          const pinned = () => !!props.lockReason && agent().agentId !== props.current;
          return (
            <RailTile
              testID={`${props.prefix}-${agent().agentId}`}
              label={agent().name}
              showName={showNames()}
              selected={props.focus === agent().agentId}
              disabled={!agent().available || pinned()}
              tooltip={<Tip label={agent().name} detail={agent().agentId !== props.current && props.switchingContext ? props.lockReason ?? t("agent.switchNote") : undefined} placement="right" />}
              onPress={() => props.onFocus(agent().agentId)}
            >
              <AgentLogo kind={agent().kind} size={18} />
            </RailTile>
          );
        }}
      </Each>
    </Scroll>
  );
}

type EffortListProps = {
  modelLabel?: string;
  efforts: string[];
  effort: string;
  defaultEffort: string;
  model: ModelView | undefined;
  onChoose: (effort: string) => void;
};

function EffortList(props: EffortListProps) {
  return (
    <>
      <View class="mx-3">
        <PickerHeader title={t("picker.reasoning")} detail={isNarrow() ? undefined : props.modelLabel} />
      </View>
      <View class="gap-0.5 px-1.5 pt-1.5">
        <If when={props.efforts.length > 0} else={<PickerNote text={t("picker.noEffort")} />}>
          <Each of={props.efforts}>
            {(entry) => {
              const label = () => reasoningLabel(entry(), props.model);
              const note = () => {
                const fallback = t("picker.default");
                return props.defaultEffort === entry() &&
                  label().toLowerCase() !== "default" && label() !== fallback ? fallback : undefined;
              };
              return (
                <PickerRow
                  testID={`effort-${entry()}`}
                  label={label()}
                  note={note()}
                  highlight={false}
                  checked={props.effort === entry()}
                  onPress={() => props.onChoose(entry())}
                />
              );
            }}
          </Each>
        </If>
      </View>
    </>
  );
}

function SpeedToggle(props: { agent: AgentView; model: ModelView | undefined }) {
  const tiers = () => props.model?.serviceTiers ?? [];
  const current = () => agentSettings(props.agent.agentId).serviceTier;
  const scope = () => t("picker.speedScope", { agent: props.agent.name });
  const options = () => [
    { value: "", label: t("picker.standard"), testID: "picker-speed-standard" },
    ...tiers().map((tier) => ({
      value: tier.id,
      label: tierLabel(tier.id, tier.name),
      icon: tier.id === "fast" ? ("zap" as const) : undefined,
      testID: `picker-speed-${tier.id}`,
    })),
  ];
  return (
    <If when={tiers().length > 0}>
      <Segmented
        testID="picker-speed"
        label={scope()}
        tooltip={<Tip label={t("picker.speed")} detail={scope()} placement="top" />}
        value={current()}
        options={options()}
        onChange={(value) => persist(saveAgentSettings(props.agent.agentId, { serviceTier: value }))}
      />
    </If>
  );
}

function PermissionMenu(props: { modes: PermissionMode[]; mode: PermissionMode; ceiling?: PermissionMode; onChoose: (mode: PermissionMode) => void }) {
  const limit = () => (props.ceiling ? permissionModes.indexOf(props.ceiling) : permissionModes.length - 1);
  const blocked = (mode: PermissionMode) => permissionModes.indexOf(mode) > limit();
  return (
    <Menu label={t("composer.permission")} align="end" placement="top" width="wide" trigger={<MenuTrigger variant="control" icon="shield" label={permissionLabel(props.mode)} testID="permission-menu" />}>
      <Each of={props.modes}>
        {(option) => (
          <MenuItem
            testID={`permission-${option()}`}
            checkable
            checked={props.mode === option()}
            disabled={blocked(option())}
            label={permissionLabel(option())}
            description={blocked(option()) ? t("permission.childLimit") : permissionHint(option())}
            onSelect={() => props.onChoose(option())}
          />
        )}
      </Each>
      <MenuSeparator />
      <MenuNote text={t("permission.inheritNote")} />
    </Menu>
  );
}

function PickerBody(props: ModelPickerProps & { onPicked: () => void }) {
  const focus = signal<string | undefined>(props.agentId);
  const query = signal("");
  const moreOpen = signal(false);
  const agent = () => props.catalog.find((entry) => entry.agentId === focus());
  const sameAgent = () => focus() === props.agentId;
  const model = () => effectiveModel(agent(), sameAgent() ? props.model : agentSettings(focus() ?? "").defaultModel);
  const all = computed(() => modelChoices(visibleModels(agent())));
  const main = computed(() => modelChoices(visibleModels(agent(), false)));
  const more = computed(() => modelChoices(visibleModels(agent()).filter((model) => model.more)));
  const needle = () => query().trim().toLowerCase();
  const choices = () => needle() ? all() : [...main(), ...more()];
  const chosen = () => choices().find((choice) => choice.modelId === model() || choice.variants.some((variant) => variant.modelId === model()));
  const chosenModel = () => modelOf(agent(), model());
  const effort = () => effectiveEffort(agent(), model(), sameAgent() ? props.effort : agentSettings(focus() ?? "").defaultEffort);
  const fold = () => !needle() && more().length > 0;
  const direct = () => {
    if (!needle() && agent()?.kind === "fake" && !more().length) {
      return main().filter((entry) => featuredScenarios.has(entry.modelId));
    }
    if (!needle()) return main();
    return all().filter((entry) =>
      entry.name.toLowerCase().includes(needle()) ||
      entry.modelId.toLowerCase().includes(needle()) ||
      entry.variants.some((variant) => variant.modelId.toLowerCase().includes(needle()))
    );
  };
  const list = () => fold() && moreOpen() ? [...direct(), ...more()] : direct();
  const kind = () => agent()?.kind ?? "";
  const showKeys = () => !isNarrow();
  const focusAgent = (id: string) => {
    if (id !== focus()) moreOpen.set(false);
    focus.set(id);
    query.set("");
  };
  const commit = (model: string, effort: string) => {
    const id = focus();
    if (!id || (!sameAgent() && props.agentLockReason)) return false;
    props.onChoose(id, model, effort);
    return true;
  };
  const commitAndClose = (model: string, effort: string) => {
    if (commit(model, effort)) props.onPicked();
  };
  const pick = (choice: ModelChoice) => {
    const current = effort();
    const variant = choice.variants.find((entry) => entry.level === current) ?? choice.variants[0];
    if (variant) {
      commitAndClose(variant.modelId, "");
      return;
    }
    const supported = effortsFor(agent(), choice.modelId);
    const fallback = defaultEffortOf(agent(), choice.modelId);
    const kept = current === "" || supported.includes(current) ? current : fallback;
    commitAndClose(choice.modelId, supported.length ? kept : "");
  };
  const levels = () => {
    const choice = chosen();
    if (!choice) return [];
    return choice.variants.length ? choice.variants.map((variant) => variant.level) : effortsFor(agent(), choice.modelId);
  };
  const chooseEffort = (level: string) => {
    const choice = chosen();
    if (!choice) return;
    const variant = choice.variants.find((variant) => variant.level === level);
    commit(variant?.modelId ?? choice.modelId, variant ? "" : level);
  };
  const effortList = () => (
    <EffortList
      modelLabel={chosen()?.name}
      efforts={levels()}
      effort={effort()}
      defaultEffort={chosenModel()?.defaultEffort ?? ""}
      model={chosenModel()}
      onChoose={chooseEffort}
    />
  );
  const row = (entry: () => ModelChoice) => {
    const shortcut = () => list().findIndex((choice) => choice.modelId === entry().modelId) + 1;
    return (
      <PickerRow
        testID={`model-${entry().modelId}`}
        label={entry().name}
        leading={<AgentLogo kind={kind()} />}
        checked={chosen()?.modelId === entry().modelId}
        shortcutColumn={showKeys()}
        shortcut={shortcut() <= 9 ? `mod+${shortcut()}` : undefined}
        onPress={() => pick(entry())}
      />
    );
  };
  for (let index = 1; index <= 9; index += 1) {
    keymap.bind(`mod+${index}`, () => {
      const entry = list()[index - 1];
      if (entry) pick(entry);
    });
  }
  return (
    <View class="flex-col" classList={{ "w-[616px] h-[372px]": !isNarrow(), "w-[340px] h-[440px]": isNarrow() }}>
      <View class="min-h-0 flex-1 flex-row">
        <Rail catalog={props.catalog} prefix={props.agentTestID} focus={focus()} current={props.agentId} lockReason={props.agentLockReason} switchingContext={props.switchingContext} onFocus={focusAgent} />
        <View class="min-w-0 flex-1 flex-col pt-2">
          <View class="mx-3">
            <SearchField
              testID="picker-search"
              variant="underline"
              value={query()}
              placeholder={agent()?.kind === "fake" ? t("picker.scenarios") : t("picker.search")}
              autoFocus
              onChange={(value) => query.set(value)}
              onSubmit={() => {
                const first = list()[0];
                if (first) pick(first);
              }}
            />
          </View>
          <Scroll class="min-h-0 flex-1" contentClass="gap-0.5 px-1.5 py-1.5">
            <If when={agent()?.available && choices().length === 0 && !query()}>
              <PickerRow label={t("picker.useAgent", { agent: agent()?.name ?? "" })} checked={sameAgent()} onPress={() => commitAndClose("", "")} />
            </If>
            <Each of={direct()} key={(entry) => entry.modelId}>{row}</Each>
            <If when={fold()}>
              <View class="mt-1 border-t border-line-1 pt-1">
                <Pressable testID="picker-more-models" label={t("picker.moreModels")} shape="option"
                  selected={moreOpen()} onPress={() => moreOpen.update((open) => !open)}>
                  <Icon name={moreOpen() ? "chevron-down" : "chevron-right"} size={12} tone="3" />
                  <Txt grow tone="3">{t("picker.moreModels")}</Txt>
                  <Txt size="small" tone="4">{String(more().length)}</Txt>
                </Pressable>
              </View>
              <If when={moreOpen()}>
                <Each of={more()} key={(entry) => entry.modelId}>{row}</Each>
              </If>
            </If>
            <If when={list().length === 0 && query().length > 0}>
              <PickerNote text={t("picker.noMatch")} />
            </If>
          </Scroll>
        </View>
        <If when={agent()?.kind !== "fake"}>
          <Scroll class="shrink-0 border-l border-line-1 pt-2" classList={{ "w-[212px]": !isNarrow(), "w-[116px]": isNarrow() }}>
            {effortList()}
          </Scroll>
        </If>
      </View>
      <View class="h-11 shrink-0 flex-row items-center gap-2 border-t border-line-1 px-2">
        <If when={agent()}>{(current) => <SpeedToggle agent={current()} model={chosenModel()} />}</If>
        <View class="flex-1" />
        <If when={sameAgent()}>
          <PermissionMenu modes={agent()?.capabilities.permissionModes ?? []} mode={props.permission} ceiling={props.permissionCeiling} onChoose={props.onPermission} />
        </If>
      </View>
    </View>
  );
}

export function ModelPicker(props: ModelPickerProps) {
  const open = props.open ?? signal(false);
  const agent = () => props.catalog.find((entry) => entry.agentId === props.agentId);
  const model = () => effectiveModel(agent(), props.model);
  const effort = () => effectiveEffort(agent(), model(), props.effort);
  const selected = () => modelOf(agent(), model());
  return (
    <Popover
      open={open()}
      onOpenChange={(next) => open.set(next)}
      placement="top"
      align="end"
      trigger={
        <MenuTrigger
          variant="picker"
          testID={props.testID}
          leading={<If when={agent()}>{(found) => <AgentLogo kind={found().kind} size={14} testID={`${props.testID}-logo`} />}</If>}
          label={pickerName(agent(), props.agentId, model())}
          detail={effort() ? reasoningLabel(effort(), selected()) : undefined}
          detailTestID={`${props.testID}-effort`}
          detailIcon={fastTier(agent(), model()) ? "zap" : undefined}
        />
      }
    >
      <PickerBody {...props} onPicked={() => open.set(false)} />
    </Popover>
  );
}
