import { computed, signal, View } from "nsh";
import { watch } from "../../../lib/reactive";
import { t } from "nsh/i18n";
import { environmentName } from "../../../shared/names";
import type { EnvironmentView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { Pressable } from "../../../ui/Pressable";
import { settingCell } from "../../../ui/styles";
import { Txt } from "../../../ui/Txt";
import { addLinkedMachine, BatchDialog, LinkDialog, peerDescription, removeLink } from "../LinkedMachines";
import { canLinkFrom, type PeerDirection, type PeerLine, type PeerLists } from "./peerLines";
import type { MapRequest } from "./linkGesture";

export function PeerDirections(props: {
  machines: EnvironmentView[];
  directory: PeerLists;
  selected: string | null;
  picked: string | null;
  pick: (id: string | null) => void;
  refresh: () => void;
  request: MapRequest | null;
  open: (request: MapRequest | null) => void;
}) {
  const notice = signal<string | null>(null);
  const graph = () => props.directory.graph();
  const machine = (id: string | null) => props.machines.find((env) => env.envId === id);
  const title = (item: PeerDirection) => {
    const target = machine(item.target);
    return target ? environmentName(target) : item.link.label;
  };
  const label = (line: PeerLine) => {
    const from = environmentName(machine(line.first.source));
    return [from, line.reverse ? "↔" : "→", title(line.first)].join(" ");
  };
  const canWrite = (id: string | null) => canLinkFrom(props.directory, id);
  const from = () => canWrite(props.selected) ? machine(props.selected) : undefined;
  const current = () => graph().lines.find((line) => line.id === props.picked);
  const direction = (line: PeerLine) => line.reverse ? [line.first, line.reverse] : [line.first];
  const choose = (id: string) => {
    notice.set(null);
    props.pick(props.picked === id ? null : id);
  };
  const refresh = (message: string | null) => {
    props.open(null);
    notice.set(message);
    props.refresh();
  };
  const remove = (item: PeerDirection) => {
    const host = machine(item.source);
    if (host) void removeLink(host, item.link, refresh);
  };
  const reverse = () => {
    const line = current();
    if (!line || line.reverse || !canWrite(line.first.target)) return;
    const source = machine(line.first.target);
    if (source) return { source, target: line.first.source };
  };
  const chosenSource = () => {
    const state = props.request;
    return state && canWrite(state.source.envId) ? state : undefined;
  };
  watch(() => props.picked, (id) => { if (id) props.directory.inspect(); });
  watch(computed(() => !!props.request && !chosenSource()), (lost) => {
    if (lost) props.open(null);
  });
  return (
    <If when={from() || graph().lines.length || notice() || chosenSource()}>
      <View class={`mt-3 gap-1 pt-2 -mx-3 ${settingCell}`} testID="env-map-peers">
        <View class="flex-row flex-wrap items-center gap-x-2">
          <Txt size="small" tone="3" weight="medium">{t("peer.title")}</Txt>
          <IconButton icon="refresh" size="small" label={t("connect.refresh")} testID="env-map-refresh"
            busy={props.directory.loading()} disabled={props.directory.loading()} onPress={props.directory.refresh} />
          <View class="flex-1" />
          <If when={from()}>
            {(source) => (
              <Button label={t("peer.dialog", { name: environmentName(source()) })} testID="env-map-link"
                onPress={() => props.open({ source: source() })} />
            )}
          </If>
        </View>
        <View class="flex-row flex-wrap gap-1">
          <Each of={graph().lines} key={(line) => line.id}>
            {(line) => (
              <Pressable shape="chip" label={label(line())} selected={props.picked === line().id}
                testID={`env-map-path-${line().id}`} onPress={() => choose(line().id)}>
                <View class="min-w-0 shrink px-2 py-1">
                  <Txt size="small" lines={1} shrink tone={direction(line()).some((item) => props.directory.warning(item.link)) ? "warning" : "2"}>
                    {label(line())}
                  </Txt>
                </View>
              </Pressable>
            )}
          </Each>
        </View>
        <If when={current()}>
          {(line) => (
            <View testID="env-map-link-details" class="gap-1 pt-1">
              <Each of={direction(line())} key={(item) => item.source}>
                {(item) => (
                  <View class="flex-row flex-wrap items-center gap-x-2 gap-y-1 py-1">
                    <View class="min-w-40 flex-1 gap-0.5">
                      <Txt size="small" weight="medium">{t("peer.canAccess", {
                        source: environmentName(machine(item().source)), target: title(item()),
                      })}</Txt>
                      <Txt size="small" tone={props.directory.warning(item().link) ? "warning" : "3"}>{peerDescription(item().link, props.directory.now())}</Txt>
                    </View>
                    <If when={canWrite(item().source)}>
                      <If when={item().link.canPair && !machine(item().target)}>
                        <Button label={t("peer.addHere")} testID="env-map-pair"
                          onPress={() => addLinkedMachine(item().source, item().link.envId)} />
                      </If>
                      <Button label={t("peer.renew")} testID={`env-map-renew-${item().source}`} onPress={() => {
                        const source = machine(item().source);
                        if (source) props.open({ source, target: item().target });
                      }} />
                      <Button label={t("peer.remove")} testID={`env-map-unlink-${item().source}`} onPress={() => remove(item())} />
                    </If>
                  </View>
                )}
              </Each>
              <If when={reverse()}>
                {(offer) => <Button label={t("peer.reverse", { name: environmentName(offer().source) })} testID="env-map-back"
                  onPress={() => props.open(offer())} />}
              </If>
            </View>
          )}
        </If>
        <If when={notice()}>{(message) => <Txt tone="warning" size="small">{message()}</Txt>}</If>
      </View>
      <If when={chosenSource()}>
        {(request) => (
          <If when={request().batch} else={
            <LinkDialog env={request().source} links={props.directory.read(request().source.envId)?.links ?? []}
              initial={request().target} indirect={request().indirect} close={() => props.open(null)} linked={refresh} />
          }>
            <BatchDialog env={request().source} initial={request().selection} close={() => props.open(null)} refresh={props.refresh} />
          </If>
        )}
      </If>
    </If>
  );
}
