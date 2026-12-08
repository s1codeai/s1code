import { computed, signal, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { toggled } from "../../lib/collections";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { environmentName } from "../../shared/names";
import { LOCAL } from "../../store/session";
import type { ConnectEnvironmentView, EnvironmentView } from "../../store/types";
import { Glyph } from "../../ui/Glyph";
import { IconButton } from "../../ui/IconButton";
import { Segmented } from "../../ui/Segmented";
import { SettingCard, SettingGroup, SettingsHeader } from "../../ui/Setting";
import { Txt } from "../../ui/Txt";
import { targetRow } from "../settings/navigation";
import { Row, settingText } from "../settings/rows";
import { CloudRow } from "./CloudRow";
import { RemoteActions, RemoteBody, RemoveUnlinked } from "./EnvironmentDetails";
import { EnvironmentsMap } from "./map/EnvironmentsMap";
import { relayStatus, type RelayAvailability } from "./map/relayAvailability";
import { FleetUpdateButton, MachineUpdateButton, UpdateSubtitle } from "../updates/SettingsUpdates";
import { RemoteStatus } from "./RemoteStatus";

type Mode = "map" | "list";

const remoteNone = settingText("remote.none");
const expanded = signal(new Set<string>());

export const remoteEntry = (env: EnvironmentView) => settingText("settings.group.remote", { scope: env.envId, label: environmentName(env) });

function RemoteRow(props: { env: EnvironmentView }) {
  const open = () => expanded().has(props.env.envId);
  return (
    <Row
      entry={remoteEntry(props.env)}
      title={environmentName(props.env)}
      testID={`env-remote-${props.env.envId}`}
      detail={
        <View class="items-start">
          <RemoteStatus env={props.env} />
          <UpdateSubtitle envId={props.env.envId} version />
          <RemoveUnlinked env={props.env} />
        </View>
      }
      body={open() ? <RemoteBody env={props.env} /> : undefined}
    >
      <RemoteActions env={props.env}>
        <MachineUpdateButton envId={props.env.envId} />
        <IconButton
          icon={open() ? "chevron-down" : "chevron-right"}
          size={26}
          iconSize={14}
          label={open() ? t("remote.hideDetails") : t("remote.showDetails")}
          onPress={() => expanded.update((current) => toggled(current, props.env.envId))}
          testID={`env-remote-toggle-${props.env.envId}`}
        />
      </RemoteActions>
    </Row>
  );
}

function RemoteDetails(props: { env: EnvironmentView }) {
  return (
    <View class="min-w-0 gap-3 p-3">
      <View class="min-w-0 gap-0.5">
        <Txt weight="semibold" shrink>{environmentName(props.env)}</Txt>
        <RemoteStatus env={props.env} />
        <UpdateSubtitle envId={props.env.envId} version />
      </View>
      <View class="flex-row flex-wrap items-center gap-1.5">
        <RemoteActions env={props.env} details />
        <MachineUpdateButton envId={props.env.envId} />
        <RemoveUnlinked env={props.env} />
      </View>
      <RemoteBody env={props.env} />
    </View>
  );
}

function OfferedDetails(props: { env: ConnectEnvironmentView; availability?: RelayAvailability }) {
  const status = () => relayStatus(props.availability);
  return (
    <View class="gap-1 p-3">
      <Txt weight="semibold">{props.env.label}</Txt>
      <View class="min-w-0 flex-row items-center gap-1">
        <Glyph kind={status().glyph} />
        <Txt size="small" tone="3" shrink>{status().text}</Txt>
      </View>
      <If when={status().reason}>{(reason) => <Txt size="small" tone="destructive" shrink>{reason()}</Txt>}</If>
    </View>
  );
}

export function EnvironmentsSection(props: {
  local?: EnvironmentView;
  remote: EnvironmentView[];
  cloud: ConnectEnvironmentView[];
  relayAvailability: ReadonlyMap<string, RelayAvailability>;
  localDetails: (stacked: boolean) => JSX.Element;
  add: JSX.Element;
}) {
  const width = signal(0);
  const picked = signal<Mode | null>(null);
  const selected = signal(LOCAL);
  let detailsView: ViewRef | undefined;
  const reveal = pending();
  const select = (id: string) => {
    selected.set(id);
    reveal.frame(() => detailsView?.reveal({ vertical: "nearest", animated: false }));
  };
  const roomForMap = () => width() >= 600;
  const sidePanel = () => width() >= 840;
  const showMap = () => roomForMap() && picked() !== "list";
  const pinned = computed(() => props.remote.filter((env) => env.pinned));
  const others = computed(() => props.remote.filter((env) => !env.pinned));
  const remote = () => props.remote.find((env) => env.envId === selected());
  const offered = () => props.cloud.find((env) => env.envId === selected());
  const activeId = () => remote()?.envId ?? offered()?.envId ?? LOCAL;
  watch(targetRow, (target) => {
    if (target && props.remote.some((env) => remoteEntry(env).id === target)) picked.set("list");
    if (target && target === "settings.env.restart") selected.set(LOCAL);
  });
  return (
    <View onLayout={({ bounds }) => width.set(bounds.size.width)}>
      <View class="flex-row flex-wrap items-center justify-between gap-2 pb-3">
        <View class="min-w-[240px] flex-1">
          <SettingsHeader title={t("settings.page.environment")} description={t("settings.environmentHint")} />
        </View>
        <View class="shrink-0 flex-row items-center gap-2 px-2">
          <If when={roomForMap()}>
            <Segmented<Mode>
              label={t("env.map.view")}
              value={showMap() ? "map" : "list"}
              options={[
                { value: "map", label: t("env.map.mode"), testID: "env-show-map" },
                { value: "list", label: t("env.map.list"), testID: "env-show-list" },
              ]}
              onChange={(value) => picked.set(value)}
            />
          </If>
          <FleetUpdateButton />
          {props.add}
        </View>
      </View>
      <If when={showMap()} else={
        <View testID="env-list">
          <SettingCard>{props.localDetails(false)}</SettingCard>
          <If when={pinned().length > 0}>
            <SettingGroup label={t("env.pinned")} testID="env-pinned-group">
              <Each of={pinned()} key={(env) => env.envId}>{(env) => <RemoteRow env={env()} />}</Each>
            </SettingGroup>
          </If>
          <SettingGroup label={pinned().length > 0 ? t("env.others") : t("settings.group.remote")} testID="env-remote-group">
            <If when={props.remote.length + props.cloud.length > 0} else={
              <Row entry={remoteNone} title={t("remote.none")} description={t("remote.noneHint")} testID="env-remote-empty" />
            }>
              <Each of={others()} key={(env) => env.envId}>{(env) => <RemoteRow env={env()} />}</Each>
              <Each of={props.cloud} key={(env) => env.envId}>
                {(env) => <CloudRow env={env()} availability={props.relayAvailability.get(env().envId)} />}
              </Each>
            </If>
          </SettingGroup>
        </View>
      }>
        <View class="gap-3" classList={{ "flex-row items-start": sidePanel() }}>
          <View class="min-w-0" classList={{ "flex-1": sidePanel() }}>
            <EnvironmentsMap
              local={props.local}
              remote={[...pinned(), ...others()]}
              cloud={props.cloud}
              availability={props.relayAvailability}
              selected={activeId()}
              onSelect={select}
            />
          </View>
          <View testID="env-map-details" ref={(view) => { detailsView = view; }} class="min-w-0" classList={{ "w-[310px] shrink-0": sidePanel() }}>
            <SettingCard>
              <If when={remote()} else={
                <If when={offered()} else={props.localDetails(sidePanel())}>
                  {(env) => <OfferedDetails env={env()} availability={props.relayAvailability.get(env().envId)} />}
                </If>
              }>
                {(env) => <RemoteDetails env={env()} />}
              </If>
            </SettingCard>
          </View>
        </View>
      </If>
    </View>
  );
}
