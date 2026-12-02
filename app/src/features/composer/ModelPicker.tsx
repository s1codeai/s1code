import { computed, keymap, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { agentSettings, saveAgentSettings, type AgentView, type ModelView, type PermissionMode } from "../../store/client";
import { AgentLogo } from "../../ui/AgentLogo";
import { Button } from "../../ui/Button";
import { isNarrow } from "../../ui/layout";
import { Menu, MenuItem, MenuNote, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { PickerHeader, PickerNote, PickerRow, RailTile } from "../../ui/PickerParts";
import { Popover } from "../../ui/Popover";
import { Segmented } from "../../ui/Segmented";
import { SearchField } from "../../ui/TextField";
import { Tip } from "../../ui/Tip";
import { effortLabel, effortsFor, modelName, tierLabel, visibleModels } from "../settings/common";
import { persist } from "../shell/feedback";
import { modelChoices, type ModelChoice } from "./modelChoices";
import { permissionHint, permissionLabel, permissionModes } from "./permission";

export type ModelPickerProps = {
  catalog: AgentView[];
  agentId: string | undefined;
  model: string;
  effort: string;
  permission: PermissionMode;
  plan?: boolean;
  onPlan?: (plan: boolean) => void;
  planLocked?: boolean;
  permissionCeiling?: PermissionMode;
  agentLockReason?: string;
  switchingContext?: boolean;
  testID: string;
  onChoose: (agentId: string, model: string, effort: string) => void;
  onPermission: (mode: PermissionMode) => void;
};

const featuredScenarios = new Set(["sidebar-development", "delegate", "worktree", "approvals"]);

export function pickerName(agent: AgentView | undefined, agentId: string | undefined, model: string): string {
  return model ? modelName(agent, model) : (agent?.name ?? agentId ?? t("new.noAgents"));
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
  onChoose: (effort: string) => void;
};

function EffortList(props: EffortListProps) {
  return (
    <>
      <View class="mx-3">
        <PickerHeader title={t("picker.reasoning")} detail={isNarrow() ? undefined : props.modelLabel} />
      </View>
      <View class="gap-0.5 px-1.5 pt-1.5">
        <If when={props.efforts.length > 0} else={<PickerNote text={props.modelLabel ? t("picker.noEffort") : t("picker.selectModel")} />}>
          <Each of={props.efforts}>
            {(entry) => (
              <PickerRow
                testID={`effort-${entry()}`}
                label={effortLabel(entry())}
                note={props.defaultEffort === entry() ? t("picker.default") : undefined}
                highlight={false}
                checked={props.effort === entry()}
                onPress={() => props.onChoose(entry())}
              />
            )}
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

function PickerBody(props: ModelPickerProps & { close: () => void }) {
  const focus = signal<string | undefined>(props.agentId);
  const query = signal("");
  const agent = () => props.catalog.find((entry) => entry.agentId === focus());
  const sameAgent = () => focus() === props.agentId;
  const pendingModelId = signal<string | undefined>(undefined);
  const model = () => pendingModelId() ?? (sameAgent() ? props.model : agentSettings(focus() ?? "").defaultModel);
  const choices = computed(() => modelChoices(visibleModels(agent())));
  const chosen = () => choices().find((choice) => choice.modelId === model() || choice.variants.some((variant) => variant.modelId === model()));
  const chosenModel = () => agent()?.models.find((entry) => entry.modelId === model());
  const effort = () => {
    const variant = chosen()?.variants.find((variant) => variant.modelId === model());
    if (variant) return pendingModelId() === undefined ? variant.level : "";
    return sameAgent() && model() === props.model ? props.effort : "";
  };
  const list = () => {
    const needle = query().trim().toLowerCase();
    const all = choices();
    if (!needle && agent()?.kind === "fake") return all.filter((entry) => featuredScenarios.has(entry.modelId));
    if (!needle) return all;
    return all.filter((entry) =>
      entry.name.toLowerCase().includes(needle) ||
      entry.modelId.toLowerCase().includes(needle) ||
      entry.variants.some((variant) => variant.modelId.toLowerCase().includes(needle))
    );
  };
  const kind = () => agent()?.kind ?? "";
  const showKeys = () => !isNarrow();
  const focusAgent = (id: string) => {
    focus.set(id);
    pendingModelId.set(undefined);
    query.set("");
  };
  const commit = (model: string, effort: string) => {
    const id = focus();
    if (!id || (!sameAgent() && props.agentLockReason)) return;
    props.onChoose(id, model, effort);
    props.close();
  };
  const pick = (choice: ModelChoice) => {
    if (!choice.variants.length && !effortsFor(agent(), choice.modelId).length) commit(choice.modelId, "");
    else pendingModelId.set(choice.modelId);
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
      onChoose={chooseEffort}
    />
  );
  for (let index = 1; index <= 9; index += 1) {
    keymap.bind(`mod+${index}`, () => {
      const entry = list()[index - 1];
      if (entry) pick(entry);
    });
  }
  return (
    <View class="flex-col" classList={{ "w-[616px] h-[372px]": !isNarrow(), "w-[340px] h-[440px]": isNarrow() }}>
      <View class="min-h-0 flex-1 flex-row">
        <Rail catalog={props.catalog} prefix={props.testID.replace(/-menu$/, "")} focus={focus()} current={props.agentId} lockReason={props.agentLockReason} switchingContext={props.switchingContext} onFocus={focusAgent} />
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
              <PickerRow label={t("picker.useAgent", { agent: agent()?.name ?? "" })} checked={sameAgent()} onPress={() => commit("", "")} />
            </If>
            <Each of={list()} key={(entry) => entry.modelId}>
              {(entry) => (
                <PickerRow
                  testID={`model-${entry().modelId}`}
                  label={entry().name}
                  leading={<AgentLogo kind={kind()} size={14} />}
                  checked={chosen()?.modelId === entry().modelId}
                  shortcutColumn={showKeys()}
                  shortcut={list().indexOf(entry()) < 9 ? `mod+${list().indexOf(entry()) + 1}` : undefined}
                  onPress={() => pick(entry())}
                />
              )}
            </Each>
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
        <If when={sameAgent() && agent()?.capabilities.plan && props.onPlan}>
          <Button testID="picker-plan" label={t("composer.planMode")} selected={props.plan} disabled={props.planLocked} onPress={() => props.onPlan?.(!props.plan)} />
        </If>
        <If when={sameAgent()}>
          <PermissionMenu modes={agent()?.capabilities.permissionModes ?? []} mode={props.permission} ceiling={props.permissionCeiling} onChoose={props.onPermission} />
        </If>
      </View>
    </View>
  );
}

export function ModelPicker(props: ModelPickerProps) {
  const open = signal(false);
  const agent = () => props.catalog.find((entry) => entry.agentId === props.agentId);
  const label = () => {
    const model = pickerName(agent(), props.agentId, props.model);
    return props.effort ? t("picker.modelWithEffort", { model, effort: effortLabel(props.effort) }) : model;
  };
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
          label={label()}
        />
      }
    >
      <PickerBody {...props} close={() => open.set(false)} />
    </Popover>
  );
}
