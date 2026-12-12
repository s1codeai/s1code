import { computed, keymap, Scroll, signal, type Signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Chevron, layoutNext } from "../../ui/motion";
import { agentSettings, saveAgentSettings } from "../../store/settings";
import { modelName, modelOf, pickerSelection, visibleModels, type SelectionResolver } from "../../store/models";
import type { AgentView, ModelSelectionView, ModelView, PermissionMode } from "../../store/types";
import { IconButton } from "../../ui/IconButton";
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
import { effortLabel, tierLabel } from "../../shared/models";
import { persist } from "../../shared/feedback";
import { favoriteIcon } from "../settings/favoriteIcon";
import { defaultVariant, familyName, modelChoices, modelMatchRank, type ModelChoice } from "./modelChoices";
import { permissionHint, permissionLabel, permissionModes, supportedMode } from "./permission";

export type ModelPickerProps = {
  open?: Signal<boolean>;
  offset?: number;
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
  return familyName(agent?.models ?? [], model) ?? modelName(agent, model);
}

function effectiveEffort(agent: AgentView | undefined, selection: ModelSelectionView | undefined): string {
  if (!selection) return "";
  const variant = modelChoices(agent?.models ?? [])
    .flatMap((choice) => choice.variants)
    .find((entry) => entry.modelId === selection.modelId);
  return variant?.level ?? selection.effort;
}

function reasoningLabel(level: string, model: ModelView | undefined): string {
  const name = model?.effortNames?.find((entry) => entry.id === level)?.name;
  if (name) return name;
  if (level === "default") return t("picker.default");
  if (level === "off") return t("effort.off");
  return effortLabel(level);
}

const favoritesTab = ":favorites";

function Rail(props: { catalog: AgentView[]; prefix: string; focus: string | undefined; lockReason?: string; switchingContext?: boolean; current: string | undefined; onFocus: (id: string) => void }) {
  const showNames = () => !isNarrow() && new Set(props.catalog.map((agent) => agent.kind)).size < props.catalog.length;
  return (
    <Scroll class="shrink-0 border-r border-line-1" classList={{ "w-12": !showNames(), "w-[152px]": showNames() }} contentClass="gap-1 py-2">
      <RailTile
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
            if (!agent().available) return t("picker.agentUnavailable");
            if (!other()) return undefined;
            return props.lockReason ?? (props.switchingContext ? t("agent.switchNote") : undefined);
          };
          return (
            <RailTile
              testID={`${props.prefix}-${agent().agentId}`}
              label={agent().name}
              showName={showNames()}
              selected={props.focus === agent().agentId}
              disabled={!agent().available || (other() && !!props.lockReason)}
              tooltip={<Tip label={agent().name} detail={detail()} placement="right" />}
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

function SpeedToggle(props: { model: ModelView | undefined; tier: string; onChoose: (tier: string) => void }) {
  const tiers = () => props.model?.serviceTiers ?? [];
  const options = () => [
    { value: "default", label: t("picker.standard"), testID: "picker-speed-standard" },
    ...(tiers().length ? tiers().filter((tier) => tier.id !== "default") : [{ id: "fast", name: "" }]).map((tier) => ({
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
      disabled={!tiers().length}
      value={props.tier || "default"}
      options={options()}
      onChange={props.onChoose}
    />
  );
}

function PermissionMenu(props: { modes: PermissionMode[]; currentModes: PermissionMode[]; mode: PermissionMode; ceiling?: PermissionMode; onChoose: (mode: PermissionMode) => void }) {
  const limit = () => (props.ceiling ? permissionModes.indexOf(props.ceiling) : permissionModes.length - 1);
  const disabledReason = (mode: PermissionMode) => {
    if (permissionModes.indexOf(mode) > limit()) return t("permission.childLimit");
    if (!props.currentModes.includes(mode)) return t("picker.permissionUnavailable");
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

type ModelRow = { agent: AgentView; choice: ModelChoice; favoriteId: string; favorite: boolean; exact?: boolean };

function rowKey(row: ModelRow): string {
  return `${row.agent.agentId}/${row.choice.modelId}`;
}

function agentRows(agent: AgentView, envId: string): ModelRow[] {
  const models = visibleModels(agent);
  const favorites = agentSettings(agent.agentId, envId).favoriteModels;
  return modelChoices(models).map((choice) => {
    const favoriteId = [choice.modelId, ...choice.variants.map((variant) => variant.modelId)].find((id) => favorites.includes(id));
    return { agent, choice, favoriteId: favoriteId ?? defaultVariant(choice, models), favorite: favoriteId !== undefined };
  }).sort((left, right) => Number(right.favorite) - Number(left.favorite));
}

function selectionResolver(props: ModelPickerProps): SelectionResolver {
  return props.resolveSelection ?? ((agentId, modelId, current) => pickerSelection(props.envId, agentId, modelId, current));
}

function PickerBody(props: ModelPickerProps & { onPicked: () => void }) {
  const resolve = selectionResolver(props);
  const catalog = computed(() => props.catalog.filter((agent) => agent.enabled));
  const currentId = () => props.selection?.agentId;
  const current = computed(() => props.selection
    ? resolve(props.selection.agentId, undefined, props.selection)
    : undefined);
  const selectable = (agent: AgentView) => agent.available && (!props.agentLockReason || agent.agentId === currentId());
  const favorites = computed(() => catalog().filter((agent) => agent.available).flatMap((agent) => {
    const ids = agentSettings(agent.agentId, props.envId).favoriteModels;
    return visibleModels(agent).filter((model) => ids.includes(model.modelId)).map((model): ModelRow => ({
      agent, favoriteId: model.modelId, favorite: true, exact: true,
      choice: { modelId: model.modelId, name: model.name, variants: [] },
    }));
  }));
  const focus = signal<string | undefined>(favorites().some((entry) => selectable(entry.agent)) ? favoritesTab : currentId());
  const query = signal("");
  const moreOpen = signal(false);
  const needle = () => query().trim().toLowerCase();
  const agent = () => {
    const current = catalog().find((entry) => entry.agentId === currentId());
    if (needle() || focus() === favoritesTab) return current;
    return catalog().find((entry) => entry.agentId === focus() && selectable(entry)) ?? current;
  };
  const shown = computed(() => {
    const id = agent()?.agentId;
    return id ? resolve(id, undefined, props.selection) : undefined;
  });
  const chosenModel = () => modelOf(agent(), shown()?.modelId ?? "");
  const chosenFamily = () => modelChoices(agent()?.models ?? []).find((choice) =>
    choice.modelId === shown()?.modelId || choice.variants.some((variant) => variant.modelId === shown()?.modelId));
  const levels = () => {
    const variants = chosenFamily()?.variants;
    return variants?.length ? variants.map((variant) => variant.level) : chosenModel()?.efforts ?? [];
  };
  const rows = computed(() => {
    const current = agent();
    return current ? agentRows(current, props.envId) : [];
  });
  const more = computed(() => rows().filter((row) =>
    !row.favorite && modelOf(row.agent, row.choice.modelId)?.more));
  const fold = () => !needle() && focus() !== favoritesTab && more().length > 0;
  const direct = computed(() => {
    const term = needle();
    if (term) {
      return catalog().filter((agent) => agent.available).flatMap((agent) => agentRows(agent, props.envId))
        .map((row) => ({ row, rank: modelMatchRank(row.choice, term) }))
        .filter(({ rank }) => rank > 0)
        .sort((a, b) => b.rank - a.rank || Number(b.row.favorite) - Number(a.row.favorite))
        .map(({ row }) => row);
    }
    if (focus() === favoritesTab) return favorites();
    const main = rows().filter((row) => !more().includes(row));
    if (agent()?.kind === "fake" && !more().length) {
      return main.filter((row) => row.favorite || featuredScenarios.has(row.choice.modelId));
    }
    return main;
  });
  const list = () => fold() && moreOpen() ? [...direct(), ...more()] : direct();
  const focusAgent = (id: string) => {
    if (id !== focus()) moreOpen.set(false);
    focus.set(id);
    query.set("");
  };
  const pick = (row: ModelRow) => {
    if (!selectable(row.agent)) return;
    const previous = resolve(row.agent.agentId, undefined, props.selection);
    const variant = row.choice.variants.find((entry) => entry.modelId === previous.modelId);
    const id = variant?.modelId ?? defaultVariant(row.choice, row.agent.models);
    props.onChoose(resolve(row.agent.agentId, id, props.selection));
    props.onPicked();
  };
  const chooseEffort = (level: string) => {
    const choice = shown();
    if (!choice) return;
    const variant = chosenFamily()?.variants.find((entry) => entry.level === level);
    if (variant) props.onChoose(resolve(choice.agentId, variant.modelId, props.selection));
    else props.onChoose({ ...choice, effort: level });
  };
  const chooseTier = (serviceTier: string) => {
    const choice = shown();
    if (choice) props.onChoose({ ...choice, serviceTier });
  };
  const row = (entry: () => ModelRow) => {
    const checked = () => currentId() === entry().agent.agentId && (
      current()?.modelId === entry().choice.modelId ||
      (!entry().exact && entry().choice.variants.some((variant) => variant.modelId === current()?.modelId))
    );
    const shortcut = () => list().findIndex((row) => rowKey(row) === rowKey(entry())) + 1;
    const favoriteLabel = () => entry().favorite ? t("settings.provider.unfavorite") : t("settings.provider.favorite");
    return (
      <PickerRow
        testID={`model-${entry().choice.modelId}`}
        label={entry().choice.name}
        leading={<AgentLogo kind={entry().agent.kind} />}
        checked={checked()}
        inlineCheck
        disabled={!selectable(entry().agent)}
        shortcutColumn={!isNarrow()}
        shortcut={shortcut() <= 9 ? `mod+${shortcut()}` : undefined}
        tooltip={!selectable(entry().agent) && props.agentLockReason ? <Tip label={props.agentLockReason} placement="top" /> : undefined}
        accessoryShown={entry().favorite || isNarrow()}
        accessory={
          <IconButton
            testID={`favorite-${entry().favoriteId}`}
            icon={favoriteIcon(entry().favorite)}
            iconSize={14}
            size={24}
            label={favoriteLabel()}
            onPress={() => persist(saveAgentSettings(entry().agent.agentId, {
              modelFavorite: { modelId: entry().favoriteId, favorite: !entry().favorite },
            }, props.envId))}
          />
        }
        onPress={() => pick(entry())}
      />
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
  const modes = () => agent()?.capabilities.permissionModes ?? [];
  const currentModes = () => catalog().find((entry) => entry.agentId === currentId())?.capabilities.permissionModes ?? [];
  const permission = () => supportedMode(modes().filter((mode) => !props.permissionCeiling
    || permissionModes.indexOf(mode) <= permissionModes.indexOf(props.permissionCeiling)), props.permission ?? "approvalRequired");
  return (
    <View class="flex-col" classList={{ "w-[616px] h-[372px]": !isNarrow(), "w-[340px] h-[440px]": isNarrow() }}>
      <View class="min-h-0 flex-1 flex-row">
        <Rail catalog={catalog()} prefix={props.agentTestID} focus={focus()} current={currentId()} lockReason={props.agentLockReason} switchingContext={props.switchingContext} onFocus={focusAgent} />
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
            <If when={agent()?.available && !rows().length && !needle() && focus() !== favoritesTab}>
              <PickerRow label={t("picker.useAgent", { agent: agent()?.name ?? "" })} checked={currentId() === agent()?.agentId}
                onPress={() => {
                  const choice = shown();
                  if (!choice) return;
                  props.onChoose(choice);
                  props.onPicked();
                }} />
            </If>
            <Each of={direct()} key={rowKey}>{row}</Each>
            <If when={!needle() && focus() === favoritesTab && !favorites().length}>
              <PickerNote text={t("picker.noFavorites")} />
            </If>
            <If when={fold()}>
              <View class="mt-1 border-t border-line-1 pt-1">
                <Pressable testID="picker-more-models" label={t("picker.moreModels")} shape="option"
                  selected={moreOpen()} onPress={() => { layoutNext(); moreOpen.update((open) => !open); }}>
                  <Chevron open={moreOpen()} small tone="3" />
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
        <Scroll class="shrink-0 border-l border-line-1 pt-2" classList={{ "w-[212px]": !isNarrow(), "w-[116px]": isNarrow() }}>
          <EffortList modelLabel={chosenFamily()?.name} efforts={levels()} effort={effectiveEffort(agent(), shown())}
            defaultEffort={chosenModel()?.defaultEffort ?? ""} model={chosenModel()} onChoose={chooseEffort} />
        </Scroll>
      </View>
      <If when={!!props.onPermission}>
        <View class="h-11 shrink-0 flex-row items-center gap-2 border-t border-line-1 px-2">
          <SpeedToggle model={chosenModel()} tier={shown()?.serviceTier ?? ""} onChoose={chooseTier} />
          <View class="flex-1" />
          <If when={modes().length > 0} else={
            <Pressable shape="chip" label={t("composer.permission")} disabled testID="permission-menu"
              tooltip={<Tip label={t("picker.noPermission")} placement="top" />} onPress={() => {}}>
              <Icon name="shield" size={14} tone="3" />
              <Txt size="small" tone="3">{t("composer.permission")}</Txt>
            </Pressable>
          }>
            <PermissionMenu modes={modes()} currentModes={currentModes()} mode={permission()} ceiling={props.permissionCeiling} onChoose={(mode) => props.onPermission?.(mode)} />
          </If>
        </View>
      </If>
    </View>
  );
}

export function ModelPicker(props: ModelPickerProps) {
  const open = props.open ?? signal(false);
  const agent = () => props.catalog.find((entry) => entry.agentId === props.selection?.agentId);
  const resolve = selectionResolver(props);
  const current = computed(() => props.selection ? resolve(props.selection.agentId, undefined, props.selection) : undefined);
  const model = () => current()?.modelId ?? "";
  const effort = () => effectiveEffort(agent(), current());
  const selected = () => modelOf(agent(), model());
  return (
    <Popover
      open={open()}
      onOpenChange={(next) => open.set(next)}
      placement={props.onPermission ? "top" : "bottom"}
      align="end"
      offset={props.offset}
      trigger={
        <MenuTrigger
          variant="picker"
          testID={props.testID}
          leading={<If when={props.triggerLabel ? undefined : agent()}>{(found) => <AgentLogo kind={found().kind} size={14} testID={`${props.testID}-logo`} />}</If>}
          label={props.triggerLabel ?? pickerName(agent(), props.selection?.agentId, model())}
          detail={!props.triggerLabel && effort() ? reasoningLabel(effort(), selected()) : undefined}
          detailTestID={`${props.testID}-effort`}
          detailIcon={props.onPermission && current()?.serviceTier && current()?.serviceTier !== "default" ? "zap" : undefined}
        />
      }
    >
      <If when={open()}><PickerBody {...props} onPicked={() => open.set(false)} /></If>
    </Popover>
  );
}
