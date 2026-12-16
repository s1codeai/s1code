import { computed, context, keymap, signal, View, windowSize, type KeyEvent, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { pending } from "../../lib/timers";
import { effortLabel } from "../../shared/models";
import { modelFamilyName, modelOf, type SelectionResolver } from "../../store/models";
import type { AgentView, ModelSelectionView, PermissionMode } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { IconButton } from "../../ui/IconButton";
import { MenuTrigger } from "../../ui/Menu";
import { Swap } from "../../ui/motion";
import { Popover, popoverMargin, popoverRoom } from "../../ui/Popover";
import { CapsuleControls } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { favoriteIcon } from "../settings/favoriteIcon";
import { effortEnergy, effortState } from "./effort";
import { fastTier, fastTiers, LevelTitle, PersistentButton, ResetButton, SpeedButton } from "./EffortControls";
import { EffortSlider } from "./EffortSlider";
import { ModelCatalog } from "./ModelCatalog";
import { ModelDock } from "./ModelDock";
import { ModelReel } from "./ModelReel";
import { PermissionMenu } from "./PermissionMenu";
import { favoritesTab, pickerState, rowKey, selectionResolver, type ChooseModel, type CommitTiming, type PickerNavigation, type PickerPanel, type PickerState } from "./pickerState";

export type { PickerPanel } from "./pickerState";
export const createPickerPanel = () => signal<PickerNavigation | null>(null);
export const MainPickerPanel = context<PickerPanel | null>(null);

export type ModelPickerProps = {
  panel?: PickerPanel;
  envId: string;
  catalog: AgentView[];
  selection?: ModelSelectionView;
  permission?: PermissionMode;
  permissionCeiling?: PermissionMode;
  agentLockReason?: string;
  switchingContext?: boolean;
  testID: string;
  agentTestID: string;
  triggerLabel?: string;
  resolveSelection?: SelectionResolver;
  owner?: string;
  onChoose: ChooseModel;
  onPermission?: (mode: PermissionMode) => void;
};

const cardWidth = 320;
const catalogHeight = 348;

function pickerName(agent: AgentView | undefined, agentId: string | undefined, model: string): string {
  if (!model) return agent?.name ?? agentId ?? t("new.noAgents");
  const selected = modelOf(agent, model);
  return selected ? modelFamilyName(selected) : model;
}

type OpenPickerProps = ModelPickerProps & { panel: PickerPanel; room: number | undefined; preview: (choice: ModelSelectionView | null) => void };

const letters = Array.from("abcdefghijklmnopqrstuvwxyz");
const searchKeys = [...letters, ...letters.map((key) => `shift+${key}`), ...Array.from("0123456789-./")];
const typed = (event: KeyEvent) => event.defaultPrevented && Array.from(event.key).length === 1;

function PickerCard(props: { picker: OpenPickerProps; state: PickerState }) {
  const state = props.state;
  const kind = () => state.active()?.kind;
  const effort = computed(() => effortState(state.active(), state.current()));
  const energy = computed(() => effortEnergy(effort()));
  const disabled = () => state.active()?.available !== true;
  const tiers = () => fastTiers(effort().model);
  const tier = () => state.current()?.serviceTier ?? "";
  const quick = () => tiers().findIndex((entry) => entry.id === tier()) + 1;
  const speed = () => (1 + 0.9 * quick()) * (effort().persistent ? 1.5 : 1);
  const adjustable = () => effort().levels.length > 0;
  const title = () => {
    if (adjustable()) return effortLabel(effort().level, effort().model);
    return !effort().model && props.picker.triggerLabel ? props.picker.triggerLabel : t("picker.noEffort");
  };
  const starred = () => state.selectedRow()?.favorite === true;
  let resume: string | undefined;
  const choose = (level: string, timing?: CommitTiming) => {
    const selection = state.current();
    if (!selection || disabled()) return;
    const variant = effort().variants.find((entry) => entry.level === level);
    state.choose(variant ? state.resolve(selection.agentId, variant.modelId, selection) : { ...selection, effort: level }, timing);
  };
  const persist = () => {
    if (effort().persistent) return choose(resume ?? effort().fallback);
    resume = effort().level;
    choose("persistent");
  };
  const pristine = () => effort().level === effort().fallback && quick() === 0;
  const reset = () => {
    const selection = state.current();
    if (!selection) return;
    const serviceTier = quick() ? "default" : selection.serviceTier;
    const variant = effort().variants.find((entry) => entry.level === effort().fallback);
    state.choose({ ...selection, modelId: variant?.modelId ?? selection.modelId, effort: variant ? selection.effort : effort().fallback, serviceTier });
  };
  const items = computed(() => {
    const rows = state.wheel().map((row) => ({
      id: rowKey(row),
      label: row.choice.name,
      kind: state.focus() === favoritesTab ? row.agent.kind : undefined,
      testID: `model-${row.choice.modelId}`,
    }));
    if (rows.length) return rows;
    return [{ id: "", label: pickerName(state.active(), state.currentId(), state.current()?.modelId ?? ""), kind: undefined, testID: "model-none" }];
  });
  const selected = () => {
    const row = state.wheel().find(state.isSelected);
    return row ? rowKey(row) : undefined;
  };
  const ready = pending();
  const land = (view: ViewRef) => ready.frame(() => view.focus());
  return (
    <View class="flex-col px-3 pb-3 pt-3" testID="picker-card">
      <View class="relative h-7 flex-row items-center gap-0.5">
        <LevelTitle text={title()} kind={kind()} energy={energy()} quiet={!adjustable()} description={effort().description} />
        <IconButton icon="search" size={28} label={t("picker.openSearch")} tip={{ placement: "top" }} testID="picker-open-search" onPress={() => state.change({ catalog: true })} />
        <IconButton
          testID="picker-favorite"
          icon={favoriteIcon(starred())}
          size={28}
          label={starred() ? t("settings.provider.unfavorite") : t("settings.provider.favorite")}
          tip={{ placement: "top" }}
          disabled={!state.selectedRow()}
          onPress={() => {
            const row = state.selectedRow();
            if (row) state.toggleFavorite(row);
          }}
        />
        <View class="flex-1" />
        <If when={!!props.picker.onPermission}>
          <SpeedButton model={effort().model} kind={kind()} tier={tier()} disabled={disabled()}
            onChoose={(serviceTier) => {
              const selection = state.current();
              if (selection) state.choose({ ...selection, serviceTier });
            }} />
        </If>
        <ResetButton disabled={disabled() || pristine()} onPress={reset} />
      </View>
      <View class="-mx-2 mb-3 mt-2">
        <ModelReel
          label={t("picker.models")}
          tab={state.focus() ?? ""}
          items={items()}
          selected={selected()}
          reelRef={land}
          onStep={state.step}
          onPick={(id) => {
            const row = state.wheel().find((entry) => rowKey(entry) === id);
            if (row) state.pick(row);
          }}
        />
      </View>
      <View class="h-7 flex-row items-center">
        <EffortSlider
          kind={kind()}
          stops={effort().stops}
          level={effort().level}
          full={effort().persistent}
          energy={energy()}
          speed={speed()}
          disabled={disabled()}
          label={t("picker.reasoning")}
          valueText={title()}
          description={effort().description}
          onPreview={(level) => choose(level, "held")}
          onCommit={(level) => choose(level)}
        />
        <If when={effort().canPersist}>
          <PersistentButton on={effort().persistent} kind={kind()} disabled={disabled()}
            description={effort().persistentDescription} onPress={persist} />
        </If>
      </View>
      <View class="mt-5.5">
        <ModelDock
          catalog={state.agents()}
          prefix={props.picker.agentTestID}
          focus={state.focus()}
          current={state.currentId()}
          kind={kind()}
          compact={false}
          named={new Set(state.agents().map((agent) => agent.kind)).size < state.agents().length}
          favorites={state.favorites().length > 0}
          lockReason={props.picker.agentLockReason}
          switchingContext={props.picker.switchingContext}
          onOpen={(id) => state.open(id)}
        />
      </View>
    </View>
  );
}

function PickerBody(props: OpenPickerProps) {
  const state = pickerState(props);
  for (let index = 1; index <= 9; index += 1) {
    keymap.bind(`mod+${index}`, () => {
      const entry = (state.searching() ? state.list() : state.wheel())[index - 1];
      if (entry) state.pick(entry);
    }, { when: "always" });
  }
  keymap.bind("mod+shift+arrowup", () => state.cycle(-1), { when: "always" });
  keymap.bind("mod+shift+arrowdown", () => state.cycle(1), { when: "always" });
  const size = () => {
    const { width, height } = windowSize();
    const inset = popoverMargin() + 1;
    return {
      width: Math.min(cardWidth, width - inset * 2),
      height: state.searching() ? Math.min(catalogHeight, height - inset * 2, props.room ?? Infinity) : undefined,
    };
  };
  return (
    <View testID="picker-panel" class="min-h-0 flex-col overflow-hidden" style={size()}
      captureKeys={state.searching() ? "none" : searchKeys}
      onKeyDown={(event) => {
        if (!state.searching() && typed(event)) state.change({ catalog: true, query: event.key });
      }}>
      <Swap value={state.searching()} kind={(open) => open ? "forward" : "back"} class="min-h-0 flex-1 flex-col">
        <If when={state.searching()} else={<PickerCard picker={props} state={state} />}>
          <ModelCatalog
            prefix={props.agentTestID}
            state={state}
            lockReason={props.agentLockReason}
            switchingContext={props.switchingContext}
            onClose={() => props.panel.set(null)}
          />
        </If>
      </Swap>
    </View>
  );
}

export function ModelPicker(props: ModelPickerProps) {
  const composer = CapsuleControls();
  const panel = props.panel ?? createPickerPanel();
  const open = computed(() => panel() !== null);
  const preview = signal<ModelSelectionView | null>(null);
  const resolve = selectionResolver(props);
  const selection = computed(() => props.selection ? resolve(props.selection.agentId, undefined, props.selection) : undefined);
  const current = () => preview() ?? selection();
  const agent = () => props.catalog.find((entry) => entry.agentId === current()?.agentId);
  const effort = computed(() => effortState(agent(), current()));
  const label = () => props.triggerLabel ?? pickerName(agent(), current()?.agentId, current()?.modelId ?? "");
  const detail = () => !props.triggerLabel && (effort().level || effort().levels.length) ? effortLabel(effort().level, effort().model) : undefined;
  const fast = () => props.onPermission && fastTier(effort().model, current()?.serviceTier);
  const fastIcon = () => {
    const speed = fast();
    return speed ? { name: "zap" as const, label: speed, testID: `${props.testID}-fast` } : undefined;
  };
  const tipDetail = () => [agent()?.name, detail(), fast()].filter((part) => part && part !== label()).join(" · ");
  const room = popoverRoom(open);
  const fit = () => room.fit(props.onPermission ? "top" : "bottom");
  return (
    <View class="min-w-0 max-w-full shrink flex-row items-center gap-1">
      <Popover
        open={open()}
        onOpenChange={(next) => panel.set(next ? {} : null)}
        placement={fit().placement}
        align="end"
        margin={popoverMargin()}
        soft
        trigger={
          <MenuTrigger
            ref={room.ref}
            variant="picker"
            hideChevron={composer}
            testID={props.testID}
            leading={<If when={props.triggerLabel ? undefined : agent()}>{(found) => <AgentLogo kind={found().kind} size={14} testID={`${props.testID}-logo`} />}</If>}
            label={label()}
            detail={detail()}
            tooltip={!open() && !props.triggerLabel ? <Tip label={label()} detail={tipDetail()} placement="top" /> : undefined}
            detailTestID={`${props.testID}-effort`}
            detailIcon={fastIcon()}
          />
        }
      >
        <If when={open()}><PickerBody {...props} panel={panel} room={fit().height} selection={selection()} preview={preview.set} /></If>
      </Popover>
      <If when={props.onPermission}>
        {(choose) => (
          <PermissionMenu
            modes={agent()?.capabilities.permissionModes ?? []}
            mode={props.permission ?? "approvalRequired"}
            ceiling={props.permissionCeiling}
            onChoose={(mode) => choose()(mode)}
          />
        )}
      </If>
    </View>
  );
}
