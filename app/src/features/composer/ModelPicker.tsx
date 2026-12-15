import { computed, context, keymap, Scroll, signal, type InputRef, type KeyEvent, type ScrollRef, type Signal, View, type ViewRef, windowSize } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { Chevron, layoutNext } from "../../ui/motion";
import { listKeys, moveInList, revealAndFocus } from "../../lib/input";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { agentSettings, saveAgentSettings } from "../../store/settings";
import { modelFamilyName, modelOf, modelVariant, pickerSelection, visibleModels, type SelectionResolver } from "../../store/models";
import type { AgentView, ModelSelectionView, ModelView, PermissionMode } from "../../store/types";
import { IconButton } from "../../ui/IconButton";
import { AgentLogo } from "../../ui/AgentLogo";
import { Icon } from "../../ui/Icon";
import { isNarrow } from "../../ui/layout";
import { Menu, MenuItem, MenuNote, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { PickerHeader, PickerNote, PickerRow, RailTile } from "./PickerParts";
import { Pressable } from "../../ui/Pressable";
import { Popover, popoverMargin, popoverRoom } from "../../ui/Popover";
import { Segmented } from "../../ui/Segmented";
import { SearchField } from "../../ui/TextField";
import { Tip } from "../../ui/Tip";
import { CapsuleControls } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { effortLabel, tierLabel } from "../../shared/models";
import { persist } from "../../shared/feedback";
import { favoriteIcon } from "../settings/favoriteIcon";
import { defaultVariant, familyVariants, includesModel, modelChoices, modelMatchRank, type ModelChoice } from "./modelChoices";
import { permissionHint, permissionLabel, permissionModes, supportedMode } from "./permission";

type PickerNavigation = { tab?: string; query?: string; more?: boolean };
export type PickerPanel = Signal<PickerNavigation | null>;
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
  onChoose: (selection: ModelSelectionView) => void;
  onPermission?: (mode: PermissionMode) => void;
};

const featuredScenarios = new Set(["import-stream", "parser-guardrails", "report-polish", "diagnostic-refactor", "compatibility-spike"]);

function pickerName(agent: AgentView | undefined, agentId: string | undefined, model: string): string {
  if (!model) return agent?.name ?? agentId ?? t("new.noAgents");
  const selected = modelOf(agent, model);
  return selected ? modelFamilyName(selected) : model;
}

function activeLevel(model: ModelView | undefined, selection?: ModelSelectionView): string {
  return (model && modelVariant(model)?.level) ?? selection?.effort ?? "";
}

const favoritesTab = ":favorites";
const pickerScrollbar = {
  mode: "always",
  vertical: {
    class: "absolute inset-y-0 right-0 w-2 px-0.5 py-1",
    thumbClass: "rounded-full bg-track hover:bg-fg-4",
  },
} as const;

function namedRail(catalog: AgentView[]) {
  return !isNarrow() && new Set(catalog.map((agent) => agent.kind)).size < catalog.length;
}

function Rail(props: { catalog: AgentView[]; prefix: string; focus: string | undefined; lockReason?: string; switchingContext?: boolean; current: string | undefined; onFocus: (id: string) => void }) {
  const showNames = () => namedRail(props.catalog);
  const tabs = new Map<string, ViewRef>();
  const reveal = pending();
  watch(() => props.focus, (id) => {
    if (id) reveal.frame(() => tabs.get(id)?.reveal({ vertical: "nearest", animated: false }));
  });
  return (
    <Scroll class="shrink-0 border-r border-line-1" classList={{ "w-12": !showNames(), "w-[152px]": showNames() }} contentClass="gap-1 py-2" scrollbar={pickerScrollbar}>
      <RailTile
        buttonRef={(button) => tabs.set(favoritesTab, button)}
        testID={`${props.prefix}-favorites`}
        label={t("picker.favorites")}
        showName={showNames()}
        selected={props.focus === favoritesTab}
        tooltip={<Tip label={t("picker.favorites")} placement="right" />}
        onPress={() => props.onFocus(favoritesTab)}
      >
        <Icon name={favoriteIcon(true)} size={18} />
      </RailTile>
      <Each of={props.catalog} key={(agent) => agent.agentId}>
        {(agent) => {
          const other = () => agent().agentId !== props.current;
          const detail = () => {
            if (agent().probePending) return t("settings.status.checking");
            if (!agent().available) return t("picker.agentUnavailable");
            if (!other()) return undefined;
            return props.lockReason ?? (props.switchingContext ? t("agent.switchNote") : undefined);
          };
          return (
            <RailTile
              buttonRef={(button) => tabs.set(agent().agentId, button)}
              testID={`${props.prefix}-${agent().agentId}`}
              label={agent().name}
              showName={showNames()}
              selected={props.focus === agent().agentId}
              disabled={!agent().available || (other() && !!props.lockReason)}
              tooltip={<Tip label={agent().name} detail={detail()} placement="right" />}
              onPress={() => props.onFocus(agent().agentId)}
            >
              <AgentLogo kind={agent().kind} size={18} pulse={agent().probePending} />
            </RailTile>
          );
        }}
      </Each>
    </Scroll>
  );
}

type EffortListProps = {
  levels: string[];
  value: string;
  model?: ModelView;
  disabled: boolean;
  refs: Map<string, ViewRef>;
  onChoose: (effort: string) => void;
  onBack: () => void;
};

const navigationKeys = [...listKeys, "ArrowLeft", "ArrowRight"];

function EffortList(props: EffortListProps) {
  const hover = signal<string | null>(null);
  const focus = signal<string | null>(null);
  const hint = computed(() => {
    const level = hover() ?? focus() ?? props.value;
    return props.model?.effortNames.find((entry) => entry.id === level)?.description;
  });
  const navigate = (level: string, event: KeyEvent) => {
    hover.set(null);
    if (event.key === "ArrowLeft") return props.onBack();
    const target = moveInList(props.levels, props.levels.indexOf(level), event);
    if (target !== undefined) revealAndFocus(props.refs.get(target));
  };
  return (
    <>
      <Scroll class="min-h-0 flex-1" contentClass="px-1.5 py-1" scrollbar={pickerScrollbar}>
        <If when={props.levels.length > 0} else={<PickerNote text={t("picker.noEffort")} />}>
          <View classList={{ "flex-row flex-wrap": isNarrow(), "gap-0.5": !isNarrow() && props.levels.length < 7 }}>
            <Each of={props.levels} key={(level) => level}>
              {(level) => {
                const label = () => effortLabel(level(), props.model);
                const checked = () => props.value === level();
                const note = () => {
                  if (checked() || props.model?.defaultEffort !== level() || level() === "default") return undefined;
                  return t("picker.default");
                };
                return (
                  <View
                    classList={{ "w-1/2 px-0.5 py-px": isNarrow() }}
                    captureKeys={navigationKeys}
                    onKeyDown={(event) => navigate(level(), event)}
                    onMouseEnter={() => hover.set(level())}
                    onMouseLeave={() => hover.set(null)}
                    onFocusIn={() => focus.set(level())}
                    onFocusOut={() => focus.set(null)}
                  >
                    <PickerRow
                      testID={`effort-${level() || "default"}`}
                      buttonRef={(button) => props.refs.set(level(), button)}
                      label={label()}
                      note={note()}
                      checked={checked()}
                      disabled={props.disabled}
                      onPress={() => props.onChoose(level())}
                    />
                  </View>
                );
              }}
            </Each>
          </View>
        </If>
      </Scroll>
      <If when={hint()}>
        {(text) => (
          <View class="mx-3 shrink-0 border-t border-line-1 px-1 py-1.5">
            <Txt testID="picker-effort-description" size="small" tone="3" lines={2}>{text()}</Txt>
          </View>
        )}
      </If>
    </>
  );
}

function SpeedToggle(props: { model: ModelView | undefined; disabled: boolean; tier: string; onChoose: (tier: string) => void }) {
  const tiers = () => props.model?.serviceTiers.filter((tier) => tier.id !== "default") ?? [];
  const options = () => [
    { value: "default", label: t("picker.standard"), testID: "picker-speed-standard" },
    ...(tiers().length ? tiers() : [{ id: "fast", name: "" }]).map((tier) => ({
      value: tier.id,
      label: tierLabel(tier.id, tier.name),
      icon: /^(fast|priority|ultrafast)$/.test(tier.id) ? ("zap" as const) : undefined,
      testID: `picker-speed-${tier.id}`,
    })),
  ];
  return (
    <Segmented
      testID="picker-speed"
      label={t("picker.speed")}
      tooltip={<Tip label={t("picker.speed")} detail={tiers().length ? undefined : t("picker.noFast")} placement="top" />}
      disabled={props.disabled || !tiers().length}
      value={props.tier || "default"}
      options={options()}
      onChange={props.onChoose}
    />
  );
}

function PermissionMenu(props: { modes: PermissionMode[]; mode: PermissionMode; ceiling?: PermissionMode; onChoose: (mode: PermissionMode) => void }) {
  const limit = () => (props.ceiling ? permissionModes.indexOf(props.ceiling) : permissionModes.length - 1);
  const disabledReason = (mode: PermissionMode) => {
    if (permissionModes.indexOf(mode) > limit()) return t("permission.childLimit");
    return undefined;
  };
  return (
    <Menu label={t("composer.permission")} align="end" placement="top" width="wide" trigger={<MenuTrigger variant="control" icon="shield" label={permissionLabel(props.mode)} testID="permission-menu" />}>
      <Each of={props.modes}>
        {(option) => (
          <MenuItem
            testID={`permission-${option()}`}
            checkable
            checked={props.mode === option()}
            disabled={disabledReason(option()) !== undefined}
            label={permissionLabel(option())}
            description={disabledReason(option()) ?? permissionHint(option())}
            onSelect={() => props.onChoose(option())}
          />
        )}
      </Each>
      <MenuSeparator />
      <MenuNote text={t("permission.inheritNote")} />
    </Menu>
  );
}

type ModelRow = { agent: AgentView; model?: ModelView; choice: ModelChoice; source?: string; favoriteId: string; favorite: boolean };

function rowKey(row: ModelRow): string {
  return `${row.agent.agentId}/${row.choice.modelId}`;
}

function agentRows(agent: AgentView, envId: string): ModelRow[] {
  const models = visibleModels(agent);
  const favorites = agentSettings(agent.agentId, envId).favoriteModels;
  const byId = new Map(models.map((model) => [model.modelId, model]));
  const choices = modelChoices(models);
  const names = new Set<string>();
  const duplicates = new Set<string>();
  for (const { name } of choices) {
    if (names.has(name)) duplicates.add(name);
    names.add(name);
  }
  return choices.map((choice) => {
    const favoriteId = [choice.modelId, ...choice.variants.map((variant) => variant.modelId)].find((id) => favorites.includes(id));
    const source = duplicates.has(choice.name) ? choice.modelId.split("/")[0] : undefined;
    return { agent, model: byId.get(choice.modelId), choice, source, favoriteId: favoriteId ?? defaultVariant(choice, models), favorite: favoriteId !== undefined };
  }).sort((left, right) => Number(right.favorite) - Number(left.favorite));
}

function selectionResolver(props: ModelPickerProps): SelectionResolver {
  return props.resolveSelection ?? ((agentId, modelId, current) => pickerSelection(props.envId, agentId, modelId, current));
}

type OpenPickerProps = ModelPickerProps & { panel: PickerPanel; room: number | undefined };

type ModelCatalogProps = OpenPickerProps & {
  active?: AgentView;
  selectedMore: boolean;
  search: Signal<InputRef | undefined>;
  onFocusLevel: () => void;
};

function ModelCatalog(props: ModelCatalogProps) {
  const resolve = selectionResolver(props);
  const catalog = () => props.catalog;
  const current = () => props.selection;
  const currentId = () => current()?.agentId;
  const buttons = new Map<string, ViewRef>();
  const selectable = (agent: AgentView) => agent.available && (!props.agentLockReason || agent.agentId === currentId());
  const available = computed(() => catalog().filter((entry) => entry.available));
  const allRows = computed(() => available().flatMap((entry) => agentRows(entry, props.envId)));
  const favorites = computed(() => allRows().filter((row) => row.favorite));
  const startInFavorites = !props.agentLockReason && favorites().some((entry) => selectable(entry.agent));
  const focus = computed(() => props.panel()?.tab ?? (startInFavorites ? favoritesTab : currentId()));
  const query = () => props.panel()?.query ?? "";
  const moreOpen = () => props.panel()?.more ?? (focus() === currentId() && props.selectedMore);
  const change = (patch: PickerNavigation) => props.panel.update((view) => view && { ...view, ...patch });
  const needle = () => query().trim().toLowerCase();
  const browsed = () => catalog().find((entry) => entry.agentId === focus() && selectable(entry)) ?? props.active;
  const rows = computed(() => {
    const current = browsed();
    return current ? allRows().filter((row) => row.agent.agentId === current.agentId) : [];
  });
  const more = computed(() => rows().filter((row) => !row.favorite && row.model?.more));
  const fold = () => !needle() && focus() !== favoritesTab && more().length > 0;
  const direct = computed(() => {
    const term = needle();
    if (term) {
      return allRows()
        .map((row) => ({ row, rank: modelMatchRank(row.choice, term, row.agent.name) }))
        .filter(({ rank }) => rank > 0)
        .sort((a, b) => b.rank - a.rank || Number(b.row.favorite) - Number(a.row.favorite))
        .map(({ row }) => row);
    }
    if (focus() === favoritesTab) return favorites();
    const main = rows().filter((row) => row.favorite || !row.model?.more);
    if (browsed()?.kind === "fake" && !more().length) {
      return main.filter((row) => row.favorite || featuredScenarios.has(row.choice.modelId));
    }
    return main;
  });
  const list = computed(() => fold() && moreOpen() ? [...direct(), ...more()] : direct());
  const count = () => direct().length + (fold() ? more().length : 0);
  const scenarios = () => browsed()?.kind === "fake" && focus() !== favoritesTab;
  const shortcuts = computed(() => new Map(list().slice(0, 9).map((row, index) => [rowKey(row), `mod+${index + 1}`])));
  const isSelected = (row: ModelRow) => row.agent.agentId === currentId() && includesModel(row.choice, current()?.modelId);
  let viewport: ScrollRef | undefined;
  const reveal = pending();
  const positionList = () => reveal.frame(() => {
    const row = !needle() && list().find(isSelected);
    const button = row && buttons.get(rowKey(row));
    if (button) button.reveal({ vertical: "nearest", animated: false });
    else viewport?.scrollTo({ y: 0, animated: false });
  });
  positionList();
  const focusAgent = (id: string) => {
    change({ tab: id, query: "", more: id === focus() ? moreOpen() : undefined });
    positionList();
  };
  const pick = (row: ModelRow) => {
    if (!selectable(row.agent)) return;
    const previous = resolve(row.agent.agentId, undefined, current());
    const exact = row.choice.variants.find((variant) => variant.modelId.toLowerCase() === needle());
    const remembered = row.choice.variants.find((variant) => variant.modelId === previous.modelId);
    const id = exact?.modelId ?? remembered?.modelId ?? row.favoriteId;
    if (needle()) change({ tab: row.agent.agentId, more: undefined });
    props.onChoose(resolve(row.agent.agentId, id, current()));
  };
  const focusModel = (entry?: ModelRow) => {
    if (entry) revealAndFocus(buttons.get(rowKey(entry)));
  };
  const navigate = (row: ModelRow, event: KeyEvent) => {
    if (event.key === "ArrowLeft") return props.search()?.focus();
    if (event.key === "ArrowRight") return pick(row);
    const choices = list().filter((entry) => selectable(entry.agent));
    const index = choices.findIndex((entry) => rowKey(entry) === rowKey(row));
    focusModel(moveInList(choices, index, event));
  };
  const row = (entry: () => ModelRow) => {
    const checked = () => isSelected(entry());
    const favoriteId = () => !entry().favorite && checked() ? current()?.modelId ?? entry().favoriteId : entry().favoriteId;
    const info = () => entry().model;
    const detail = () => {
      const agent = entry().agent;
      if (needle() || focus() === favoritesTab) return agent.name;
      if (entry().source) return entry().source;
      return info()?.isDefault && !checked() ? t("picker.default") : undefined;
    };
    const tooltip = () => {
      const item = entry();
      if (!selectable(item.agent) && props.agentLockReason) return { label: props.agentLockReason };
      return { label: item.choice.name, detail: info()?.description ?? item.agent.name };
    };
    const favoriteLabel = () => entry().favorite ? t("settings.provider.unfavorite") : t("settings.provider.favorite");
    return (
      <View captureKeys={navigationKeys} onKeyDown={(event) => navigate(entry(), event)}>
        <PickerRow
          buttonRef={(button) => buttons.set(rowKey(entry()), button)}
          testID={`model-${entry().choice.modelId}`}
          label={entry().choice.name}
          note={detail()}
          leading={<AgentLogo kind={entry().agent.kind} />}
          checked={checked()}
          inlineCheck
          disabled={!selectable(entry().agent)}
          shortcutColumn={!isNarrow()}
          shortcut={shortcuts().get(rowKey(entry()))}
          tooltip={tooltip()}
          accessoryShown={entry().favorite || isNarrow()}
          accessory={
            <IconButton
              testID={`favorite-${favoriteId()}`}
              icon={favoriteIcon(entry().favorite)}
              iconSize={14}
              size={24}
              label={favoriteLabel()}
              onPress={() => persist(saveAgentSettings(entry().agent.agentId, {
                modelFavorite: { modelId: favoriteId(), favorite: !entry().favorite },
              }, props.envId))}
            />
          }
          onPress={() => pick(entry())}
        />
      </View>
    );
  };
  for (let index = 1; index <= 9; index += 1) {
    keymap.bind(`mod+${index}`, () => {
      const entry = list()[index - 1];
      if (entry) pick(entry);
    }, { when: "always" });
  }
  const cycle = (step: number) => {
    const tabs = [favoritesTab, ...catalog().filter(selectable).map((entry) => entry.agentId)];
    const index = Math.max(0, tabs.indexOf(focus() ?? ""));
    const next = tabs[(index + step + tabs.length) % tabs.length];
    if (next) focusAgent(next);
  };
  keymap.bind("mod+shift+arrowup", () => cycle(-1), { when: "always" });
  keymap.bind("mod+shift+arrowdown", () => cycle(1), { when: "always" });
  return (
    <View class="min-h-0 min-w-0 flex-1 flex-row">
      <Rail catalog={catalog()} prefix={props.agentTestID} focus={focus()} current={currentId()} lockReason={props.agentLockReason} switchingContext={props.switchingContext} onFocus={focusAgent} />
      <View class="min-w-0 flex-1 flex-col pt-2">
        <View class="mx-3" captureKeys={needle() ? ["ArrowUp", "ArrowDown"] : ["ArrowUp", "ArrowDown", "ArrowRight"]}
          onKeyDown={(event) => {
            if (event.key === "ArrowRight" && !needle()) return props.onFocusLevel();
            if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
            const choices = list().filter((entry) => selectable(entry.agent));
            focusModel(event.key === "ArrowUp" ? choices.at(-1) : choices[0]);
          }}>
          <SearchField
            inputRef={(ref) => props.search.set(ref)}
            testID="picker-search"
            variant="underline"
            value={query()}
            placeholder={scenarios() ? t("picker.scenarios") : t("picker.search")}
            trailing={<>
              <If when={!scenarios() && count() > 0}>
                <Txt size="small" tone="3" tabular testID="picker-model-count">{tn("picker.modelCount", count())}</Txt>
              </If>
              <If when={isNarrow()}>
                <IconButton icon="close" size={24} label={t("common.close")} testID="picker-close" onPress={() => props.panel.set(null)} />
              </If>
            </>}
            autoFocus={!isNarrow()}
            onChange={(value) => { change({ query: value }); positionList(); }}
            onSubmit={() => {
              const first = list().find((row) => selectable(row.agent));
              if (first) pick(first);
            }}
          />
        </View>
        <Scroll ref={(view) => { viewport = view; }} testID="picker-models" class="min-h-0 flex-1" contentClass="gap-0.5 px-1.5 py-1.5" scrollbar={pickerScrollbar}>
          <If when={browsed() && !browsed()?.available && !needle() && focus() !== favoritesTab}>
            <PickerNote text={browsed()?.probePending ? t("settings.status.checking") : t("picker.agentUnavailable")} />
          </If>
          <If when={browsed()?.available && !rows().length && !needle() && focus() !== favoritesTab}>
            <PickerRow label={t("picker.useAgent", { agent: browsed()?.name ?? "" })} checked={currentId() === browsed()?.agentId}
              onPress={() => {
                const id = browsed()?.agentId;
                if (id) props.onChoose(resolve(id, undefined, current()));
              }} />
          </If>
          <Each of={direct()} key={rowKey}>{row}</Each>
          <If when={!needle() && focus() === favoritesTab && !favorites().length}>
            <PickerNote text={t("picker.noFavorites")} />
          </If>
          <If when={fold()}>
            <View class="mt-1 border-t border-line-1 pt-1">
              <Pressable testID="picker-more-models" label={t("picker.moreModels")} shape="option"
                selected={moreOpen()} onPress={() => { layoutNext(); change({ more: !moreOpen() }); }}>
                <Chevron open={moreOpen()} size={12} tone="3" />
                <Txt grow tone="3">{t("picker.moreModels")}</Txt>
                <Txt size="small" tone="4">{String(more().length)}</Txt>
              </Pressable>
            </View>
            <If when={moreOpen()}>
              <Each of={more()} key={rowKey}>{row}</Each>
            </If>
          </If>
          <If when={list().length === 0 && query().length > 0}>
            <PickerNote text={t("picker.noMatch")} />
          </If>
        </Scroll>
      </View>
    </View>
  );
}

function PickerBody(props: OpenPickerProps) {
  const resolve = selectionResolver(props);
  const catalog = computed(() => props.catalog.filter((agent) => agent.enabled));
  const current = () => props.selection;
  const currentId = () => current()?.agentId;
  const active = computed(() => catalog().find((entry) => entry.agentId === currentId()));
  const selected = computed(() => modelOf(active(), current()?.modelId ?? ""));
  const variants = computed(() => familyVariants(visibleModels(active()), selected()));
  const levels = computed(() => {
    if (variants().length) return variants().map((variant) => variant.level);
    const model = selected();
    if (!model?.efforts.length) return [];
    if (model.defaultEffort || model.efforts.includes("default")) return model.efforts;
    return ["", ...model.efforts];
  });
  const level = () => activeLevel(selected(), current());
  const title = () => pickerName(active(), currentId(), current()?.modelId ?? "");
  const search = signal<InputRef | undefined>(undefined);
  const effortButtons = new Map<string, ViewRef>();
  const focusFrame = pending();
  const focusTarget = signal<string | null>(null);
  const focusLevel = () => {
    const first = levels()[0];
    if (first === undefined) return;
    revealAndFocus(effortButtons.get(levels().includes(level()) ? level() : first));
  };
  watch(() => {
    const choice = current();
    return choice && focusTarget() === `${choice.agentId}/${choice.modelId}`;
  }, (ready) => {
    if (!ready) return;
    focusTarget.set(null);
    focusFrame.frame(focusLevel);
  });
  const chooseModel = (choice: ModelSelectionView) => {
    props.onChoose(choice);
    focusTarget.set(`${choice.agentId}/${choice.modelId}`);
  };
  const chooseEffort = (value: string) => {
    const choice = current();
    if (!choice || !active()?.available) return;
    const variant = variants().find((entry) => entry.level === value);
    if (variant) props.onChoose(resolve(choice.agentId, variant.modelId, choice));
    else props.onChoose({ ...choice, effort: value });
  };
  const chooseTier = (serviceTier: string) => {
    const choice = current();
    if (choice && active()?.available) props.onChoose({ ...choice, serviceTier });
  };
  const modes = () => active()?.capabilities.permissionModes ?? [];
  const permission = () => supportedMode(modes().filter((mode) => !props.permissionCeiling
    || permissionModes.indexOf(mode) <= permissionModes.indexOf(props.permissionCeiling)), props.permission ?? "approvalRequired");
  const size = () => {
    const { width, height } = windowSize();
    const inset = popoverMargin() + 1;
    const wide = namedRail(catalog()) ? 716 : 612;
    return {
      width: Math.min(isNarrow() ? 420 : wide, width - inset * 2),
      height: Math.min(isNarrow() ? 536 : 372, height - inset * 2, props.room ?? Infinity),
    };
  };
  const narrowHeight = () => {
    const extra = selected()?.effortNames.some((level) => level.description) ? 34 : 0;
    const rows = Math.max(1, Math.ceil(levels().length / 2));
    return Math.min(63 + rows * 34 + extra, size().height * 0.5);
  };
  return (
    <View testID="picker-panel" class="min-h-0 flex-col" style={size()}>
      <View class="min-h-0 flex-1" classList={{ "flex-row": !isNarrow() }}>
        <ModelCatalog
          {...props}
          catalog={catalog()}
          active={active()}
          selectedMore={selected()?.more === true}
          search={search}
          onFocusLevel={focusLevel}
          onChoose={chooseModel}
        />
        <View class="min-h-0 shrink-0 flex-col border-line-1" classList={{
          "w-[208px] border-l pt-2": !isNarrow(),
          "w-full border-t": isNarrow(),
        }} style={isNarrow() ? { height: narrowHeight() } : undefined}>
          <View class="mx-3">
            <PickerHeader title={t("picker.reasoning")} detail={title()} />
          </View>
          <EffortList
            levels={levels()}
            value={level()}
            model={selected()}
            disabled={!active()?.available}
            refs={effortButtons}
            onChoose={chooseEffort}
            onBack={() => search()?.focus()}
          />
        </View>
      </View>
      <If when={!!props.onPermission}>
        <View class="shrink-0 flex-row flex-wrap items-center gap-1 border-t border-line-1 bg-surface-1 px-2.5 py-2">
          <SpeedToggle model={selected()} disabled={!active()?.available} tier={current()?.serviceTier ?? ""} onChoose={chooseTier} />
          <View class="flex-1" />
          <If when={modes().length > 0} else={
            <Pressable shape="chip" label={t("composer.permission")} disabled testID="permission-menu"
              tooltip={<Tip label={t("picker.noPermission")} placement="top" />} onPress={() => {}}>
              <Icon name="shield" size={14} tone="3" />
              <Txt size="small" tone="3">{t("composer.permission")}</Txt>
            </Pressable>
          }>
            <PermissionMenu modes={modes()} mode={permission()} ceiling={props.permissionCeiling} onChoose={(mode) => props.onPermission?.(mode)} />
          </If>
        </View>
      </If>
    </View>
  );
}

export function ModelPicker(props: ModelPickerProps) {
  const composer = CapsuleControls();
  const panel = props.panel ?? createPickerPanel();
  const open = computed(() => panel() !== null);
  const agent = () => props.catalog.find((entry) => entry.agentId === props.selection?.agentId);
  const resolve = selectionResolver(props);
  const current = computed(() => props.selection ? resolve(props.selection.agentId, undefined, props.selection) : undefined);
  const model = () => current()?.modelId ?? "";
  const selected = computed(() => modelOf(agent(), model()));
  const effort = () => activeLevel(selected(), current());
  const label = () => props.triggerLabel ?? pickerName(agent(), props.selection?.agentId, model());
  const detail = () => !props.triggerLabel && (effort() || selected()?.efforts.length) ? effortLabel(effort(), selected()) : undefined;
  const tipDetail = () => [agent()?.name, detail()].filter((part) => part && part !== label()).join(" · ");
  const room = popoverRoom(open);
  const fit = () => room.fit(props.onPermission ? "top" : "bottom");
  return (
    <Popover
      open={open()}
      onOpenChange={(next) => panel.set(next ? {} : null)}
      placement={fit().placement}
      align="end"
      margin={popoverMargin()}
      trigger={
        <MenuTrigger
          ref={room.ref}
          variant="picker"
          hideChevron={composer}
          testID={props.testID}
          leading={<If when={composer || props.triggerLabel ? undefined : agent()}>{(found) => <AgentLogo kind={found().kind} size={14} testID={`${props.testID}-logo`} />}</If>}
          label={label()}
          detail={detail()}
          tooltip={!open() && !props.triggerLabel ? <Tip label={label()} detail={tipDetail()} placement="top" /> : undefined}
          detailTestID={`${props.testID}-effort`}
          detailIcon={!composer && props.onPermission && current()?.serviceTier && current()?.serviceTier !== "default" ? "zap" : undefined}
        />
      }
    >
      <If when={open()}><PickerBody {...props} panel={panel} room={fit().height} selection={current()} /></If>
    </Popover>
  );
}
