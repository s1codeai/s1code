import { computed, keymap, signal, View, type GestureResponderEvent, type KeyEvent } from "nsh";
import { t } from "nsh/i18n";
import { Button } from "../../../ui/Button";
import { control, corner } from "../../../ui/control";
import { Icon } from "../../../ui/Icon";
import { IconButton } from "../../../ui/IconButton";
import { Pressable } from "../../../ui/Pressable";
import { Menu, MenuItem } from "../../../ui/Menu";
import { Popover } from "../../../ui/Popover";
import { watch } from "../../../lib/reactive";
import { machineName } from "../../../shared/names";
import type { EnvironmentView } from "../../../store/types";
import { focusRing } from "../../../ui/styles";
import { SearchField } from "../../../ui/TextField";
import { Tip } from "../../../ui/Tip";
import { Txt } from "../../../ui/Txt";
import { TwoWayArrows } from "./PeerPaths";
import type { LinkGesture } from "./linkGesture";

export function LinkHandle(props: {
  id: string;
  name: string;
  drag: LinkGesture;
  open: () => void;
  top: number;
}) {
  const label = () => t("peer.dialog", { name: props.name });
  const grant = (event: GestureResponderEvent) => props.drag.begin(props.id, event);
  return (
    <View testID={`env-map-handle-${props.id}`} role="button" accessibilityLabel={label()} accessibilityDescription={t("peer.drag")}
      focusable class={`group absolute -right-3.5 ${control[28].square} items-center justify-center ${corner.round} cursor-grab ${focusRing}`}
      style={{ top: props.top - 14 }}
      tooltip={<Tip label={label()} detail={t("peer.drag")} suppressed={!!props.drag.preview()} />}
      onStartShouldSetResponder={() => !props.drag.active()}
      onResponderGrant={grant} onResponderMove={props.drag.move}
      onResponderRelease={props.drag.release} onResponderTerminate={props.drag.cancel} onResponderTerminationRequest={() => false}
      onPress={(event) => { if (!event.clickCount) props.open(); }}>
      <View class="pointer-events-none size-5 items-center justify-center rounded-full bg-link border border-raised transition-transform group-hover:scale-110 motion-reduce:scale-100">
        <Icon name="plus" size={14} tone="on-ink" />
      </View>
    </View>
  );
}

function MapHelp() {
  const open = signal(false);
  return (
    <Popover open={open()} onOpenChange={open.set} align="end" size="large"
      trigger={<IconButton opensPopup size="small" icon="info" label={t("map.help")} testID="env-map-help" />}>
      <View testID="env-map-instructions" class="gap-2 p-3">
        <Txt weight="medium">{t("map.help")}</Txt>
        <Txt size="small" tone="2">{t("map.manageHint")}</Txt>
        <Txt size="small" tone="2">{t("peer.drag")}</Txt>
        <Txt size="small" tone="2">{t("map.mcpHint")}</Txt>
      </View>
    </Popover>
  );
}

export function MapToolbar(props: {
  query: string;
  change: (value: string) => void;
  find: () => void;
  next: () => void;
  matches: number;
  found: number;
  selected: number;
  sources: EnvironmentView[];
  batch: (source: EnvironmentView) => void;
  clear: () => void;
  multiple: boolean;
}) {
  const focused = signal(false);
  const composing = signal(false);
  const capture = computed(() => focused() && !composing() && !!props.query);
  watch(capture, (active) => active ? keymap.bind("escape", () => props.change(""), { when: "always", forFocus: true }) : undefined);
  const single = () => props.sources.length === 1 ? props.sources[0] : undefined;
  const multi = () => t("map.batch");
  const tip = () => <Tip label={multi()} detail={t("map.multipleHint")} />;
  return (
    <View class="flex-row flex-wrap items-center gap-x-2 gap-y-1.5 border-b border-line-1 px-3 py-1.5">
      <View class="min-w-40 max-w-60 flex-1 flex-row">
        <SearchField placeholder={t("map.find")} testID="env-map-search" value={props.query} onChange={props.change}
          onFocusChange={focused.set} onCompositionChange={composing.set} onSubmit={() => { if (!composing()) props.find(); }}
          trailing={<If when={props.query}>
            <View class="flex-row items-center">
              <Txt size="small" tone="3" testID="env-map-count" tabular>{props.matches ? `${props.found + 1}/${props.matches}` : t("map.none")}</Txt>
              <If when={props.matches > 1}>
                <IconButton icon="arrow-down" size="small" label={t("map.next")} onPress={props.next} testID="env-map-next" />
              </If>
              <IconButton icon="close" size="small" label={t("map.clear")} onPress={() => props.change("")} testID="env-map-clear" />
            </View>
          </If>} />
      </View>
      <View class="ml-auto flex-row flex-wrap items-center justify-end gap-1">
        <If when={props.selected > 0}>
          <Button size="small" label={t("map.clearSelected", { count: props.selected })} onPress={props.clear} testID="env-map-deselect" />
        </If>
        <If when={props.multiple && props.sources.length > 0}>
          <If when={single()} else={
            <Menu align="end" label={multi()} trigger={
              <Button size="small" variant="outline" opensPopup tooltip={tip()} label={multi()} testID="env-map-batch" />
            }>
              <Each of={props.sources} key={(source) => source.envId}>
                {(source) => <MenuItem icon="laptop" label={t("map.from", { name: machineName(source()) })}
                  testID={`env-map-from-${source().envId}`} onSelect={() => props.batch(source())} />}
              </Each>
            </Menu>
          }>
            {(source) => <Button size="small" variant="outline" tooltip={tip()} label={multi()}
              testID="env-map-batch" onPress={() => props.batch(source())} />}
          </If>
        </If>
        <MapHelp />
      </View>
    </View>
  );
}

export function MapLegend(props: { zoom: number; adjust: (factor: number) => void; fit: () => void; fitted: boolean; twoWay: boolean }) {
  return (
    <View class="flex-row items-center gap-2 px-3 py-1">
      <View class="min-w-0 flex-1 flex-row flex-wrap items-center gap-x-3 gap-y-1">
        <View class="flex-row items-center gap-1"><View class="w-4 h-0.5 bg-success" /><Txt size="kbd" tone="3">{t("remote.route.inUse")}</Txt></View>
        <View class="flex-row items-center gap-1"><View class="w-4 h-px bg-fg-4" /><Txt size="kbd" tone="3">{t("env.map.standby")}</Txt></View>
        <View class="flex-row items-center gap-1"><View class="w-4 border-t border-dashed border-fg-4" /><Txt size="kbd" tone="3">{t("connection.offlineShort")}</Txt></View>
        <View class="flex-row items-center gap-1"><Icon name="arrow-right" size={14} tone="link" /><Txt size="kbd" tone="3">{t("map.grant")}</Txt></View>
        <If when={props.twoWay}><View class="flex-row items-center gap-1"><TwoWayArrows /><Txt size="kbd" tone="3">{t("map.twoWay")}</Txt></View></If>
      </View>
      <View class={`flex-row items-center gap-0.5 border border-line-1 bg-raised p-0.5 ${corner.row}`}>
        <Pressable label={t("browser.zoomOut")} shape="rowMark" testID="env-map-minus" disabled={props.zoom <= 0.5}
          onPress={() => props.adjust(0.8)}><View class="h-px w-2.5 bg-fg-2" /></Pressable>
        <Txt size="kbd" tabular tone="3" testID="env-map-fit">{t("map.percent", { value: Math.round(props.zoom * 100) })}</Txt>
        <IconButton icon="plus" size="small" testID="env-map-plus" label={t("browser.zoomIn")} disabled={props.zoom >= 2} onPress={() => props.adjust(1.25)} />
        <IconButton icon="maximize" size="small" testID="env-map-center" label={t("map.fit")} disabled={props.fitted} onPress={props.fit} />
      </View>
    </View>
  );
}

export function cameraKey(event: KeyEvent, zoom: (factor: number) => void, fit: () => void) {
  if (event.modifiers.platform || event.modifiers.control || event.modifiers.alt) return;
  if (event.key === "-") zoom(0.8);
  else if (event.key === "=" || event.key === "+") zoom(1.25);
  else if (event.key === "0") fit();
}
