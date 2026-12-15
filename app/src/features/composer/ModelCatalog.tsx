import { computed, Scroll, View, type InputRef, type KeyEvent, type ScrollRef, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { listKeys, moveInList, revealAndFocus } from "../../lib/input";
import { pending } from "../../lib/timers";
import { persist } from "../../shared/feedback";
import { saveAgentSettings } from "../../store/settings";
import { AgentLogo } from "../../ui/AgentLogo";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Kbd } from "../../ui/Kbd";
import { ShortcutModifier } from "../../ui/keys";
import { isNarrow } from "../../ui/layout";
import { Chevron, layoutNext } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { SearchField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { favoriteIcon } from "../settings/favoriteIcon";
import { ModelDock } from "./ModelDock";
import { PickerNote, PickerRow } from "./PickerParts";
import { favoritesTab, rowKey, type ModelRow, type PickerState } from "./pickerState";

const scrollbar = {
  mode: "always",
  vertical: {
    class: "absolute inset-y-0 right-0 w-2 px-0.5 py-1",
    thumbClass: "rounded-full bg-track hover:bg-fg-4",
  },
} as const;

function LevelMark(props: { row: ModelRow }) {
  const levels = () => props.row.choice.variants.length
    ? props.row.choice.variants.map((variant) => variant.level as string)
    : props.row.model?.efforts ?? [];
  const steps = () => levels().filter((level) => level && level !== "default" && level !== "persistent");
  return (
    <View class="shrink-0 flex-row items-center gap-[2.5px]" accessibilityElementsHidden>
      <Each of={steps()} key={(level) => level}>{() => <View class="size-[3px] rounded-full bg-fg-4" />}</Each>
      <If when={levels().includes("persistent")}><View class="ml-0.5"><Icon name="persistent" size={14} tone="4" /></View></If>
    </View>
  );
}

export type ModelCatalogProps = {
  envId: string;
  prefix: string;
  state: PickerState;
  lockReason?: string;
  switchingContext?: boolean;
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
  const position = () => reveal.frame(() => {
    const row = !state.needle() && state.list().find(state.isSelected);
    const button = row && buttons.get(rowKey(row));
    if (button) button.reveal({ vertical: "nearest", animated: false });
    else viewport?.scrollTo({ y: 0, animated: false });
  });
  position();
  const focusModel = (entry?: ModelRow) => {
    if (entry) revealAndFocus(buttons.get(rowKey(entry)));
  };
  const reachable = () => state.list().filter((entry) => state.selectable(entry.agent));
  const navigate = (row: ModelRow, event: KeyEvent) => {
    const choices = reachable();
    const index = choices.findIndex((entry) => rowKey(entry) === rowKey(row));
    if (event.key === "ArrowUp" && index === 0) return input?.focus();
    focusModel(moveInList(choices, index, event));
  };
  const row = (entry: () => ModelRow) => {
    const checked = () => state.isSelected(entry());
    const favoriteId = () => !entry().favorite && checked() ? state.current()?.modelId ?? entry().favoriteId : entry().favoriteId;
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
          buttonRef={(button) => buttons.set(rowKey(entry()), button)}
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
            <IconButton
              testID={`favorite-${favoriteId()}`}
              icon={favoriteIcon(entry().favorite)}
              iconSize={14}
              size={24}
              label={entry().favorite ? t("settings.provider.unfavorite") : t("settings.provider.favorite")}
              onPress={() => persist(saveAgentSettings(entry().agent.agentId, {
                modelFavorite: { modelId: favoriteId(), favorite: !entry().favorite },
              }, props.envId))}
            />
          }
          onPress={() => state.pick(entry())}
        />
      </View>
    );
  };
  return (
    <View class="min-h-0 flex-1 flex-col pt-2" testID="picker-catalog">
      <View class="shrink-0 flex-row items-center gap-1 pl-2 pr-3" captureKeys={["ArrowUp", "ArrowDown"]}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") focusModel(reachable()[0]);
          if (event.key === "ArrowUp") focusModel(reachable().at(-1));
        }}>
        <IconButton icon="arrow-left" size={28} label={t("picker.back")} testID="picker-back" onPress={() => state.change({ catalog: false, query: undefined })} />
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
                <IconButton icon="close" size={24} label={t("common.close")} testID="picker-close" onPress={props.onClose} />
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
      <View class="shrink-0 border-b border-line-1 px-2.5 pb-2 pt-1">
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
      <Scroll ref={(view) => { viewport = view; }} testID="picker-models" class="min-h-0 flex-1" contentClass="gap-0.5 px-1.5 py-1.5" scrollbar={scrollbar}>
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
        <Each of={state.direct()} key={rowKey}>{row}</Each>
        <If when={!state.needle() && state.focus() === favoritesTab && !state.favorites().length}>
          <PickerNote text={t("picker.noFavorites")} />
        </If>
        <If when={state.fold()}>
          <View class="mt-1 border-t border-line-1 pt-1">
            <Pressable testID="picker-more-models" label={t("picker.moreModels")} shape="option"
              selected={state.moreOpen()} onPress={() => { layoutNext(); state.change({ more: !state.moreOpen() }); }}>
              <Chevron open={state.moreOpen()} size={12} tone="3" />
              <Txt grow tone="3">{t("picker.moreModels")}</Txt>
              <Txt size="small" tone="4">{String(state.more().length)}</Txt>
            </Pressable>
          </View>
          <If when={state.moreOpen()}>
            <Each of={state.more()} key={rowKey}>{row}</Each>
          </If>
        </If>
        <If when={state.list().length === 0 && state.query().length > 0}>
          <PickerNote text={t("picker.noMatch")} />
        </If>
      </Scroll>
    </View>
  );
}
