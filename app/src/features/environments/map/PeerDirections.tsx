import { computed, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { formatClock, joinDots, tn } from "../../../i18n/format";
import { watch } from "../../../lib/reactive";
import { machineName } from "../../../shared/names";
import { hasPermission } from "../../../store/session";
import type { EnvironmentView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Glyph } from "../../../ui/Glyph";
import { Icon } from "../../../ui/Icon";
import { IconButton } from "../../../ui/IconButton";
import { Pressable } from "../../../ui/Pressable";
import { settingCell } from "../../../ui/styles";
import { Txt } from "../../../ui/Txt";
import { prefs } from "../../settings/prefs";
import { accessHint, accessLabels, addLinkedMachine, BatchDialog, LinkDialog, peerAction, peerStatus, UnlinkButton } from "../LinkedMachines";
import { canLinkFrom, type PeerDirection, type PeerLine, type PeerLists } from "./peerLines";
import type { MapRequest } from "./linkGesture";
import { MapHelp } from "./MapControls";
import { AccessMeter } from "./PeerPaths";

function Field(props: { label: string; children: JSX.Element }) {
  return (
    <View class="flex-row items-start gap-2">
      <View class="w-20 shrink-0"><Txt tone="3" size="small">{props.label}</Txt></View>
      <View class="min-w-0 flex-1">{props.children}</View>
    </View>
  );
}

function Endpoint(props: { name: string; onPress?: () => void }) {
  return (
    <If when={props.onPress} else={<Txt weight="medium" lines={2} shrink>{props.name}</Txt>}>
      {(select) => <Pressable shape="reference" label={props.name} onPress={() => select()()}>
        <Txt weight="medium" lines={2} shrink>{props.name}</Txt>
      </Pressable>}
    </If>
  );
}

type DirectionsProps = {
  machines: EnvironmentView[];
  directory: PeerLists;
  listed: PeerLine[];
  label: (line: PeerLine) => string;
  picked: string | null;
  choose: (id: string) => void;
  selectMachine: (id: string) => void;
  refresh: () => void;
  request: MapRequest | null;
  open: (request: MapRequest | null) => void;
  tools: JSX.Element;
};

function Direction(props: Pick<DirectionsProps, "directory" | "selectMachine" | "open" | "refresh"> & {
  item: PeerDirection;
  source: EnvironmentView;
  target?: EnvironmentView;
  offerReturn: boolean;
  notify: (message: string | null) => void;
}) {
  const link = () => props.item.link;
  const writable = () => canLinkFrom(props.directory, props.item.source);
  const busy = () => props.directory.removing(props.item.source, link());
  const warn = () => props.directory.warning(link());
  const when = (at: number) => formatClock(at, prefs().timeFormat === "12h" ? "12h" : "24h", props.directory.now(), "always");
  const back = () => props.offerReturn && canLinkFrom(props.directory, props.item.target) ? props.target : undefined;
  return (
    <View class="gap-1" testID={`env-map-direction-${props.item.source}`}>
      <View class="flex-row flex-wrap items-center gap-x-2 gap-y-1 pb-0.5">
        <View class="min-w-44 flex-1 flex-row flex-wrap items-center gap-1.5">
          <Endpoint name={machineName(props.source)} onPress={() => props.selectMachine(props.item.source)} />
          <Icon name="arrow-right" size={14} tone="3" />
          <Endpoint name={props.target ? machineName(props.target) : link().label}
            onPress={props.target ? () => props.selectMachine(props.item.target) : undefined} />
        </View>
        <View class="flex-row flex-wrap items-center gap-1.5">
          <If when={back()}>
            {(source) => <Button size="small" variant="outline" label={t("peer.backShort")}
              accessibilityLabel={t("peer.reverse", { name: machineName(source()) })} testID="env-map-back" disabled={busy()}
              onPress={() => props.open({ source: source(), target: props.item.source })} />}
          </If>
          <If when={writable()}>
            <If when={link().canPair && !props.target}>
              <Button size="small" variant="outline" label={t("peer.addHere")} testID="env-map-pair" disabled={busy()}
                onPress={() => addLinkedMachine(props.item.source, link().envId)} />
            </If>
            <Button size="small" variant="outline" label={peerAction(link(), props.directory.now())} disabled={busy()}
              testID={`env-map-renew-${props.item.source}`} onPress={() => props.open({ source: props.source, target: props.item.target })} />
            <UnlinkButton env={props.source} link={link()} directory={props.directory} refresh={props.refresh}
              notify={props.notify} testID={`env-map-unlink-${props.item.source}`} />
          </If>
        </View>
      </View>
      <Field label={t("map.access")}>
        <View class="flex-row items-center gap-1.5">
          <AccessMeter access={link().access} />
          <Txt size="small" weight="medium">{accessLabels[link().access]()}</Txt>
        </View>
        <Txt size="small" tone="3">{accessHint[link().access]()}</Txt>
      </Field>
      <Field label={t("map.status")}>
        <View class="flex-row items-center gap-1">
          <Glyph kind={warn() ? "warning" : "success"} />
          <Txt size="small" shrink tone={warn() ? "warning" : "1"}>{peerStatus(link(), props.directory.now())}</Txt>
        </View>
      </Field>
      <Field label={t("map.expires")}><Txt size="small" tabular>{when(link().expiresAt)}</Txt></Field>
      <If when={link().urls.length > 0}>
        <Field label={t("map.addresses")}>
          <Each of={link().urls}>{(address) => <Txt size="code">{address()}</Txt>}</Each>
        </Field>
      </If>
      <Field label={t("map.linked")}><Txt size="small" tabular>{when(link().linkedAt)}</Txt></Field>
      <If when={link().lastReachedAt}>
        {(last) => <Field label={t("map.reached")}><Txt size="small" tabular>{when(last())}</Txt></Field>}
      </If>
    </View>
  );
}

export function PeerDirections(props: DirectionsProps) {
  const notice = signal<string | null>(null);
  const graph = () => props.directory.graph();
  const machine = (id: string) => props.machines.find((env) => env.envId === id);
  const current = () => graph().lines.find((line) => line.id === props.picked);
  const directions = (line: PeerLine) => line.reverse ? [line.first, line.reverse] : [line.first];
  const incomplete = () => props.machines.some((env) => !!props.directory.read(env.envId)?.error);
  const summaryTone = () => current() ? "3" : "2";
  const summary = () => {
    const count = graph().lines.reduce((n, line) => n + (line.reverse ? 2 : 1), 0);
    const machines = tn("map.machines", props.machines.length + graph().unsaved.length);
    if (incomplete()) return t("map.incomplete");
    if (!count && props.directory.loading()) return t("peer.checking");
    if (current()?.reverse) return t("map.bothDirections");
    if (current()) return t("map.grant");
    if (!count) return machines;
    const limited = props.machines.some((env) => !hasPermission(env.envId, "accessRead"));
    return joinDots([machines, tn("map.links", count), limited ? t("map.partial") : ""].filter(Boolean));
  };
  const refresh = (message: string | null) => {
    props.open(null);
    notice.set(message);
    props.refresh();
  };
  const chosenSource = () => {
    const state = props.request;
    return state && canLinkFrom(props.directory, state.source.envId) ? state : undefined;
  };
  let inspected: string | null = null;
  watch(computed(() => props.picked), (id) => {
    if (id || graph().lines.some((line) => line.id === inspected)) notice.set(null);
    inspected = id;
    if (id) props.directory.inspect();
  });
  watch(computed(() => !!props.request && !chosenSource()), (lost) => {
    if (lost) props.open(null);
  });
  return (
    <>
      <View class={`${settingCell} gap-1.5 py-2.5`} testID="env-map-peers">
        <View class="flex-row items-center gap-1.5">
          <Txt testID="env-map-summary" size="small" tone={incomplete() ? "warning" : summaryTone()} shrink grow>{summary()}</Txt>
          <If when={!props.picked}>{props.tools}</If>
          <MapHelp />
          <IconButton icon="refresh" size="small" label={t("connect.refresh")} testID="env-map-refresh"
            busy={props.directory.loading()} disabled={props.directory.loading()} onPress={props.directory.refresh} />
          <If when={props.picked}>
            {(id) => <IconButton icon="close" size="small" label={t("common.close")} testID="env-map-collapse" onPress={() => props.choose(id())} />}
          </If>
        </View>
        <If when={props.listed.length > 0}>
          <View class="flex-row flex-wrap gap-1">
            <Each of={props.listed} key={(line) => line.id}>
              {(line) => (
                <Pressable shape="chip" label={props.label(line())} selected={props.picked === line().id}
                  testID={`env-map-path-${line().id}`} onPress={() => props.choose(line().id)}>
                  <Txt size="small" lines={1} shrink tone={directions(line()).some((item) => props.directory.warning(item.link)) ? "warning" : "2"}>
                    {props.label(line())}
                  </Txt>
                </Pressable>
              )}
            </Each>
          </View>
        </If>
        <If when={current()}>
          {(line) => (
            <View testID="env-map-link-details" class="gap-4 pb-1.5">
              <Each of={directions(line())} key={(item) => item.source}>
                {(item) => <If when={machine(item().source)}>{(source) => (
                  <Direction item={item()} source={source()} target={machine(item().target)} offerReturn={!line().reverse}
                    directory={props.directory} selectMachine={props.selectMachine} open={props.open} refresh={props.refresh} notify={notice.set} />
                )}</If>}
              </Each>
            </View>
          )}
        </If>
        <If when={notice()}>{(message) => <Txt tone="warning" size="small" testID="env-map-notice">{message()}</Txt>}</If>
      </View>
      <If when={chosenSource()}>
        {(request) => (
          <If when={request().batch} else={
            <LinkDialog env={request().source} links={props.directory.read(request().source.envId)?.links ?? []}
              initial={request().target} indirect={request().indirect} close={() => props.open(null)} linked={refresh} />
          }>
            <BatchDialog env={request().source} initial={request().selection} presetOnly={request().presetOnly}
              close={() => props.open(null)} refresh={props.refresh} />
          </If>
        )}
      </If>
    </>
  );
}
