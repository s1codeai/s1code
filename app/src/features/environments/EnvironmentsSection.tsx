import { computed, signal, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { layoutNext } from "../../ui/motion";
import { desktopText } from "../../i18n/locale";
import { toggled } from "../../lib/collections";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { environmentName } from "../../shared/names";
import { LOCAL } from "../../store/session";
import type { ConnectEnvironmentView, EnvironmentView } from "../../store/types";
import { Glyph } from "../../ui/Glyph";
import { IconButton } from "../../ui/IconButton";
import { Segmented } from "../../ui/Segmented";
import { SettingCard, SettingGroup, SettingRow, SettingsHeader } from "../../ui/Setting";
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

function RemoteRow(props: { env: EnvironmentView; details?: boolean }) {
  const open = () => props.details || expanded().has(props.env.envId);
  return (
    <Row
      entry={remoteEntry(props.env)}
      title={environmentName(props.env)}
      testID={`env-remote-${props.env.envId}`}
      detail={<RemoteStatus env={props.env} trailing={<UpdateSubtitle envId={props.env.envId} version />} />}
      body={open() ? <RemoteBody env={props.env} /> : undefined}
    >
      <RemoveUnlinked env={props.env} />
      <RemoteActions env={props.env} details={props.details}>
        <MachineUpdateButton envId={props.env.envId} />
        <If when={!props.details}>
          <IconButton
            icon="chevron-right"
            turned={open()}
            size={26}
            iconSize={14}
            label={open() ? t("remote.hideDetails") : t("remote.showDetails")}
            onPress={() => {
              layoutNext();
              expanded.update((current) => toggled(current, props.env.envId));
            }}
            testID={`env-remote-toggle-${props.env.envId}`}
          />
        </If>
      </RemoteActions>
    </Row>
  );
}

function OfferedDetails(props: { env: ConnectEnvironmentView; availability?: RelayAvailability }) {
  const status = () => relayStatus(props.availability);
  return (
    <SettingRow
      title={props.env.label}
      description={status().reason ?? undefined}
      leading={<Glyph kind={status().glyph} />}
      testID={`env-offered-${props.env.envId}`}
    >
      <Txt size="small" tone="3" lines={1}>{status().text}</Txt>
    </SettingRow>
  );
}

export function EnvironmentsSection(props: {
  local?: EnvironmentView;
  remote: EnvironmentView[];
  cloud: ConnectEnvironmentView[];
  relayAvailability: ReadonlyMap<string, RelayAvailability>;
  localDetails: () => JSX.Element;
  add: JSX.Element;
  account?: JSX.Element;
  thisApp?: JSX.Element;
  onAdd?: () => void;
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
  const showMap = () => roomForMap() && picked() !== "list";
  const pinned = computed(() => props.remote.filter((env) => env.pinned));
  const others = computed(() => props.remote.filter((env) => !env.pinned));
  const fallbackId = () => (props.local ? LOCAL : props.remote[0]?.envId ?? props.cloud[0]?.envId ?? LOCAL);
  const known = (id: string) => (id === LOCAL ? props.local !== undefined : props.remote.some((env) => env.envId === id) || props.cloud.some((env) => env.envId === id));
  const activeId = () => (known(selected()) ? selected() : fallbackId());
  const remote = () => props.remote.find((env) => env.envId === activeId());
  const offered = () => props.cloud.find((env) => env.envId === activeId());
  watch(targetRow, (target) => {
    if (target && props.remote.some((env) => remoteEntry(env).id === target)) picked.set("list");
    if (target && target === "settings.env.restart") selected.set(LOCAL);
  });
  return (
    <View onLayout={({ bounds }) => width.set(bounds.size.width)}>
      <SettingsHeader
        title={t("settings.page.environment")}
        trailing={
          <>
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
          </>
        }
      />
      {props.account}
      {props.thisApp}
      <If when={showMap()} else={
        <View testID="env-list">
          <If when={props.local}>
            <SettingGroup label={desktopText("settings.env.thisMac")}>{props.localDetails()}</SettingGroup>
          </If>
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
        <View class="gap-3 pt-5">
          <EnvironmentsMap
            local={props.local}
            remote={[...pinned(), ...others()]}
            cloud={props.cloud}
            availability={props.relayAvailability}
            selected={activeId()}
            onSelect={select}
            onAdd={props.onAdd}
          />
          <View testID="env-map-details" ref={(view) => { detailsView = view; }} class="min-w-0">
            <SettingCard>
              <If when={remote()} else={
                <If when={offered()} else={<If when={props.local}>{props.localDetails()}</If>}>
                  {(env) => <OfferedDetails env={env()} availability={props.relayAvailability.get(env().envId)} />}
                </If>
              }>
                {(env) => <RemoteRow env={env()} details />}
              </If>
            </SettingCard>
          </View>
        </View>
      </If>
    </View>
  );
}
