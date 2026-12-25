import { cleanup, computed, keymap, Scroll, signal, untracked, View, type InputRef, type KeyEvent, type ListRef, type ScrollRef, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { listKeys, moveInList, revealAndFocus } from "../../lib/input";
import { pending } from "../../lib/timers";
import { watch } from "../../lib/reactive";
import { AgentLogo } from "../../ui/AgentLogo";
import { ControlRow } from "../../ui/ControlRow";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Kbd } from "../../ui/Kbd";
import { ShortcutModifier } from "../../ui/keys";
import { isNarrow } from "../../ui/layout";
import { Chevron } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { pinnedScrollbar } from "../../ui/scrollbar";
import { pickerList, stopDot } from "../../ui/styles";
import { SearchField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { favoriteIcon } from "../settings/favoriteIcon";
import { ModelDock } from "./ModelDock";
import { PickerNote, PickerRow } from "./PickerParts";
import { favoritesTab, rowKey, type ModelRow, type PickerState } from "./pickerState";

function LevelMark(props: { row: ModelRow }) {
  const levels = () => props.row.choice.variants.length
    ? props.row.choice.variants.map((variant) => variant.level as string)
    : props.row.model?.efforts ?? [];
  const steps = () => levels().filter((level) => level && level !== "default" && level !== "persistent");
  return (
    <View class="shrink-0 flex-row items-center gap-0.5" accessibilityElementsHidden>
      <Each of={steps()} key={(level) => level}>{() => <View class={stopDot} />}</Each>
      <If when={levels().includes("persistent")}><View class="ml-0.5"><Icon name="persistent" size={14} tone="4" /></View></If>
    </View>
  );
}

export type ModelCatalogProps = {
  prefix: string;
  state: PickerState;
  lockReason?: string;
  switchingContext?: boolean;
  onFieldFocus: (focused: boolean) => void;
  onClose: () => void;
};

export function ModelCatalog(props: ModelCatalogProps) {
  const state = props.state;
  const buttons = new Map<string, ViewRef>();
  const held = ShortcutModifier();
  const shortcuts = computed(() => new Map(state.list().slice(0, 9).map((row, index) => [rowKey(row), `mod+${index + 1}`])));
  const count = () => state.direct().length + (state.fold() ? state.more().length : 0);
  const scenarios = () => state.browsed()?.kind === "fake" && state.focus() !== favoritesTab;
  const named = () => state.needle() || state.focus() === favoritesTab;
  let input: InputRef | undefined;
  let viewport: ScrollRef | undefined;
  const reveal = pending();
  let directList: ListRef | undefined;
  let moreList: ListRef | undefined;
  let requested: string | undefined;
  const show = (entry: ModelRow, focus: boolean) => {
    const key = rowKey(entry);
    const button = buttons.get(key);
    requested = undefined;
    if (button) {
      if (focus) revealAndFocus(button);
      else button.reveal({ vertical: "nearest", animated: false });
      return;
    }
    const direct = state.direct().indexOf(entry);
    const list = direct < 0 ? moreList : directList;
    const index = direct < 0 ? state.more().indexOf(entry) : direct;
    if (!list || index < 0) return;
    if (focus) requested = key;
    list.scrollToIndex({ index, viewPosition: 0.5, animated: false });
  };
  const position = () => {
    requested = undefined;
    reveal.frame(() => {
      const row = !state.needle() && state.list().find(state.isSelected);
      if (row) show(row, false);
      else viewport?.scrollTo({ y: 0, animated: false });
    });
  };
  position();
  const focusModel = (entry?: ModelRow) => {
    if (!entry) return;
    reveal.cancel();
    show(entry, true);
  };
  const reachable = computed(() => state.list().filter((entry) => state.selectable(entry.agent)));
  const searchFocused = signal(false);
  watch(searchFocused, props.onFieldFocus);
  cleanup(() => props.onFieldFocus(false));
  watch(searchFocused, focused => focused ? keymap.bind({
    arrowdown: () => focusModel(reachable()[0]),
    arrowup: () => focusModel(reachable().at(-1)),
  }, { when: "always", forFocus: true }) : undefined);
  const navigate = (row: ModelRow, event: KeyEvent) => {
    const choices = reachable();
    const index = choices.findIndex((entry) => rowKey(entry) === rowKey(row));
    if (event.key === "ArrowUp" && index === 0) return input?.focus();
    focusModel(moveInList(choices, index, event));
  };
  const row = (entry: () => ModelRow) => {
    const key = rowKey(untracked(entry));
    let current: ViewRef | undefined;
    cleanup(() => { if (buttons.get(key) === current) buttons.delete(key); });
    const bind = (button: ViewRef) => {
      current = button;
      buttons.set(key, button);
      if (requested !== key) return;
      reveal.frame(() => {
        if (requested !== key || buttons.get(key) !== button) return;
        requested = undefined;
        revealAndFocus(button);
      });
    };
    const checked = () => state.isSelected(entry());
    const detail = () => {
      if (named()) return entry().agent.name;
      if (entry().source) return entry().source;
      return entry().model?.isDefault && !checked() ? t("picker.default") : undefined;
    };
    const tooltip = () => {
      const item = entry();
      if (!state.selectable(item.agent) && props.lockReason) return { label: props.lockReason };
      return { label: item.choice.name, detail: item.model?.description ?? item.agent.name };
    };
    return (
      <View captureKeys={listKeys} onKeyDown={(event) => navigate(entry(), event)}>
        <PickerRow
          buttonRef={bind}
          testID={`model-${entry().choice.modelId}`}
          label={entry().choice.name}
          note={detail()}
          leading={<AgentLogo kind={entry().agent.kind} />}
          checked={checked()}
          inlineCheck
          disabled={!state.selectable(entry().agent)}
          tooltip={tooltip()}
          trailing={
            <If when={held() ? shortcuts().get(rowKey(entry())) : undefined} else={<LevelMark row={entry()} />}>
              {(keys) => <Kbd keys={keys()} />}
            </If>
          }
          accessoryShown={entry().favorite || isNarrow()}
          accessory={
            <ControlRow height={24} place="optionEnd"><IconButton
              testID={`favorite-${state.favoriteTarget(entry())}`}
              icon={favoriteIcon(entry().favorite)}
              label={entry().favorite ? t("settings.provider.unfavorite") : t("settings.provider.favorite")}
              onPress={() => state.toggleFavorite(entry())}
            /></ControlRow>
          }
          onPress={() => state.pick(entry())}
        />
      </View>
    );
  };
  const models = (rows: () => ModelRow[], ref: (list: ListRef) => void) => (
    <If when={rows().length > 40} else={<Each of={rows()} key={rowKey}>{row}</Each>}>
      <VirtualRows each={rows()} listRef={ref} keyExtractor={rowKey} estimatedItemSize={isNarrow() ? 44 : 28} contentClass="gap-0.5">
        {row}
      </VirtualRows>
    </If>
  );
  return (
    <View class="min-h-0 flex-1 flex-col pt-2" testID="picker-catalog">
      <View class="shrink-0 flex-row items-center gap-1 pl-2 pr-3" onFocusIn={() => searchFocused.set(true)} onFocusOut={() => searchFocused.set(false)}>
        <IconButton icon="arrow-left" label={t("picker.back")} testID="picker-back" onPress={() => state.change({ catalog: false, query: undefined })} />
        <View class="min-w-0 flex-1">
          <SearchField
            inputRef={(ref) => { input = ref; }}
            testID="picker-search"
            variant="plain"
            value={state.query()}
            placeholder={scenarios() ? t("picker.scenarios") : t("picker.search")}
            trailing={<>
              <If when={!scenarios() && count() > 0}>
                <Txt size="small" tone="3" tabular testID="picker-model-count">{tn("picker.modelCount", count())}</Txt>
              </If>
              <If when={isNarrow()}>
                <ControlRow height={24}><IconButton icon="close" label={t("common.close")} testID="picker-close" onPress={props.onClose} /></ControlRow>
              </If>
            </>}
            autoFocus
            onChange={(query) => { state.change({ query }); position(); }}
            onSubmit={() => {
              const first = reachable()[0];
              if (first) state.pick(first);
            }}
          />
        </View>
      </View>
      <View class="relative z-10 shrink-0 border-b border-line-1 px-2.5 pb-2 pt-1">
        <ModelDock
          catalog={state.agents()}
          prefix={props.prefix}
          focus={state.needle() ? undefined : state.focus()}
          current={state.currentId()}
          kind={state.focus() === favoritesTab ? state.active()?.kind : state.browsed()?.kind}
          compact
          named
          favorites
          lockReason={props.lockReason}
          switchingContext={props.switchingContext}
          onOpen={(id) => { state.open(id); position(); }}
        />
      </View>
      <Scroll smoothWheel ref={(view) => { viewport = view; }} testID="picker-models" class="min-h-0 flex-1" contentClass={pickerList} scrollbar={pinnedScrollbar}>
        <If when={state.browsed() && !state.browsed()?.available && !named()}>
          <PickerNote text={state.browsed()?.probePending ? t("settings.status.checking") : t("picker.agentUnavailable")} />
        </If>
        <If when={state.browsed()?.available && !state.browsedRows().length && !named()}>
          <PickerRow label={t("picker.useAgent", { agent: state.browsed()?.name ?? "" })} checked={state.currentId() === state.browsed()?.agentId}
            onPress={() => {
              const id = state.browsed()?.agentId;
              if (id) state.choose(state.resolve(id, undefined, state.current()));
            }} />
        </If>
        {models(state.direct, ref => { directList = ref; })}
        <If when={!state.needle() && state.focus() === favoritesTab && !state.favorites().length}>
          <PickerNote text={t("picker.noFavorites")} />
        </If>
        <If when={state.fold()}>
          <View class="mt-1 border-t border-line-1 pt-1">
            <Pressable testID="picker-more-models" label={t("picker.moreModels")} shape="option"
              selected={state.moreOpen()} onPress={() => state.change({ more: !state.moreOpen() })}>
              <Chevron open={state.moreOpen()} size={12} tone="3" />
              <Txt grow tone="3">{t("picker.moreModels")}</Txt>
              <Txt size="small" tone="4">{String(state.more().length)}</Txt>
            </Pressable>
          </View>
          <If when={state.moreOpen()}>
            {models(state.more, ref => { moreList = ref; })}
          </If>
        </If>
        <If when={state.list().length === 0 && state.query().length > 0}>
          <PickerNote text={t("picker.noMatch")} />
        </If>
      </Scroll>
    </View>
  );
}
