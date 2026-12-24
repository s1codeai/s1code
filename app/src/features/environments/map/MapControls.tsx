import { View, type GestureResponderEvent, type KeyEvent } from "nsh";
import { t } from "nsh/i18n";
import { Button } from "../../../ui/Button";
import { control, corner } from "../../../ui/control";
import { Icon } from "../../../ui/Icon";
import { IconButton } from "../../../ui/IconButton";
import { Pressable } from "../../../ui/Pressable";
import { Segmented } from "../../../ui/Segmented";
import { focusRing } from "../../../ui/styles";
import { SearchField } from "../../../ui/TextField";
import { Tip } from "../../../ui/Tip";
import { Txt } from "../../../ui/Txt";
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
      focusable class={`absolute -right-3.5 ${control[28].square} items-center justify-center ${corner.round} cursor-grab ${focusRing}`}
      style={{ top: props.top - 14 }}
      tooltip={<Tip label={label()} detail={t("peer.drag")} suppressed={!!props.drag.preview()} />}
      onStartShouldSetResponder={() => !props.drag.active()}
      onResponderGrant={grant} onResponderMove={props.drag.move}
      onResponderRelease={props.drag.release} onResponderTerminate={props.drag.cancel} onResponderTerminationRequest={() => false}
      onPress={(event) => { if (!event.clickCount) props.open(); }}>
      <View class="pointer-events-none size-5 items-center justify-center rounded-full bg-link border border-raised">
        <Icon name="plus" size={14} tone="on-ink" />
      </View>
    </View>
  );
}

export function MapToolbar(props: {
  wide: boolean;
  graph: boolean;
  switchView: (map: boolean) => void;
  query: string;
  change: (value: string) => void;
  find: () => void;
  matches: number;
  found: number;
  selected: number;
  canBatch: boolean;
  batch: () => void;
  clear: () => void;
}) {
  return (
    <View class="flex-row flex-wrap items-center gap-2 pb-3">
      <If when={props.wide}>
        <Segmented<"map" | "list"> label={t("map.view")} value={props.graph ? "map" : "list"}
          options={[
            { value: "map", label: t("map.graph"), testID: "env-map-graph" },
            { value: "list", label: t("map.list"), testID: "env-map-list" },
          ]}
          onChange={(value) => props.switchView(value === "map")} />
      </If>
      <View class="min-w-35 flex-1 flex-row">
        <SearchField placeholder={t("map.find")} testID="env-map-search" value={props.query} onChange={props.change} onSubmit={props.find}
          trailing={<If when={props.query}>
            <View class="flex-row items-center">
              <Txt size="small" tone="3" testID="env-map-count" tabular>{props.matches ? `${props.found + 1}/${props.matches}` : t("map.none")}</Txt>
              <If when={props.matches > 1}>
                <IconButton icon="arrow-down" size="small" label={t("map.next")} onPress={props.find} testID="env-map-next" />
              </If>
              <IconButton icon="close" size="small" label={t("map.clear")} onPress={() => props.change("")} testID="env-map-clear" />
            </View>
          </If>} />
      </View>
      <If when={props.selected > 0}>
        <Button label={t("map.clearSelected", { count: props.selected })} onPress={props.clear} testID="env-map-deselect" />
      </If>
      <If when={props.canBatch}>
        <Button variant="outline" label={t("peer.batch")} onPress={props.batch} testID="env-map-batch" />
      </If>
    </View>
  );
}

export function MapLegend(props: { zoom: number; adjust: (factor: number) => void; fit: () => void; links: boolean }) {
  return (
    <View class="flex-row flex-wrap items-center gap-2 pt-2">
      <View class="flex-1 flex-row flex-wrap items-center gap-x-3 gap-y-1">
        <View class="flex-row items-center gap-1"><View class="w-4 h-0.5 bg-success" /><Txt size="small" tone="3">{t("remote.route.inUse")}</Txt></View>
        <View class="flex-row items-center gap-1"><View class="w-4 h-px bg-fg-4" /><Txt size="small" tone="3">{t("env.map.standby")}</Txt></View>
        <View class="flex-row items-center gap-1"><View class="w-4 border-t border-dashed border-fg-4" /><Txt size="small" tone="3">{t("connection.offlineShort")}</Txt></View>
        <If when={props.links}><View class="flex-row items-center gap-1"><Icon name="arrow-right" size={14} tone="link" /><Txt size="small" tone="link">{t("peer.title")}</Txt></View></If>
      </View>
      <View class="flex-row items-center gap-1">
        <Pressable label={t("browser.zoomOut")} shape="chip" testID="env-map-minus" disabled={props.zoom <= 0.5}
          onPress={() => props.adjust(0.8)}><View class="h-px w-2.5 bg-fg-2" /></Pressable>
        <Pressable label={t("map.fit")} shape="chip" testID="env-map-fit" onPress={props.fit}>
          <Txt size="small" tabular tone="2">{t("map.percent", { value: Math.round(props.zoom * 100) })}</Txt>
        </Pressable>
        <IconButton icon="plus" size="small" testID="env-map-plus" label={t("browser.zoomIn")} disabled={props.zoom >= 2} onPress={() => props.adjust(1.25)} />
        <IconButton icon="maximize" size="small" testID="env-map-center" label={t("map.fit")} onPress={props.fit} />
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
