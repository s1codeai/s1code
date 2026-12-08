import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Row, settingText, SwitchRow, Target, type SettingEntry } from "../rows";
import { formatDuration } from "../../../i18n/format";
import { saveMaintenance } from "../../../store/settings";
import { localEnvironment, remoteEnvironments, settings, isLive, localOnline } from "../../../store/session";
import type { ConnectionHop, DaemonInfoView, EnvironmentView, RecoveryStep, RouteView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Glyph, type GlyphKind } from "../../../ui/Glyph";
import { IconButton } from "../../../ui/IconButton";
import { SettingBlock, SettingCard, SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { Txt } from "../../../ui/Txt";
import { currentDaemonInfo, restartingDaemon, restartLocalDaemon } from "../daemon";
import { copyText, reveal } from "../../../shared/feedback";
import { shortPath } from "../../../shared/names";
import { failureText } from "../../../shared/failures";
import { connectionDetail, failureDetail, networkNames } from "../../../shared/connection";
import { environmentName } from "../../../shared/names";
import {
  copyDiagnostics,
  forget,
  moveRoute,
  openAddRoute,
  openPairDialog,
  removeRoute,
  retry,
  saveSshAlias,
  toggleEnabled,
  togglePinned,
} from "../../environments/actions";
import { toggled } from "../../../lib/collections";
import { openRenameDialog } from "../../environments/RenameDialog";
import { Switch } from "../../../ui/Switch";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../../ui/Menu";
import { TextField } from "../../../ui/TextField";
import { CloudRow, useCloudEnvironments } from "../../environments/CloudRows";

const rows = {
  restart: settingText("settings.env.restart", { aliases: ["settings.env.thisMac"] }),
  dataDir: settingText("settings.env.dataDir", { aliases: ["settings.group.paths"] }),
  file: settingText("settings.env.settingsFile"),
  database: settingText("settings.env.database"),
  logs: settingText("settings.env.logs"),
  socket: settingText("settings.env.socket"),
  shell: settingText("settings.env.path", { aliases: ["settings.group.shell"] }),
  keepAwake: settingText("settings.env.keepAwake"),
  addRemote: settingText("remote.add", { aliases: ["settings.group.remote", "remote.pair.title"], keywords: ["pair", "tailscale", "remote", "s1 connect", "relay"] }),
};

const remoteNone = settingText("remote.none");

const remoteEntry = (env: EnvironmentView) => settingText("settings.group.remote", { scope: env.envId, label: environmentName(env) });

export const environmentRows = () => {
  const daemon = currentDaemonInfo();
  return [
    rows.restart,
    rows.addRemote,
    ...remoteEnvironments().map(remoteEntry),
    ...(daemon ? [
      rows.dataDir,
      rows.database,
      rows.socket,
      ...(daemon.settingsPath ? [rows.file] : []),
      ...(daemon.logPath ? [rows.logs] : []),
      ...(daemon.shellPath ? [rows.shell] : []),
    ] : []),
    rows.keepAwake,
  ];
};

function PathRow(props: { entry: SettingEntry; path: string; testID?: string; reveal?: boolean }) {
  return (
    <Row entry={props.entry} testID={props.testID}>
      <View class="max-w-[300px] shrink">
        <Txt size="code" tone="2" lines={1} shrink>
          {shortPath(props.path)}
        </Txt>
      </View>
      <IconButton icon="copy" size={26} iconSize={14} label={t("settings.env.copy")} onPress={() => copyText(props.path)} />
      <If when={props.reveal !== false}>
        <IconButton icon="external" size={26} iconSize={14} label={t("settings.env.reveal")} onPress={() => reveal(props.path)} />
      </If>
    </Row>
  );
}

const remoteGlyphs: Record<EnvironmentView["connection"], GlyphKind> = {
  online: "success",
  connecting: "spin",
  reconnecting: "spin",
  available: "idle",
  offline: "destructive",
  blocked: "destructive",
};

const hopNames: Record<ConnectionHop, () => string> = {
  discovery: () => t("remote.hop.discovery"),
  ticket: () => t("remote.hop.ticket"),
  socket: () => t("remote.hop.socket"),
  hello: () => t("remote.hop.hello"),
  snapshot: () => t("remote.hop.snapshot"),
  live: () => t("remote.hop.live"),
  storage: () => t("remote.hop.storage"),
};

const stepTexts: Record<RecoveryStep, () => string> = {
  retry: () => t("remote.step.retry"),
  checkHost: () => t("remote.step.checkHost"),
  checkNetwork: () => t("remote.step.checkNetwork"),
  pairAgain: () => t("remote.step.pairAgain"),
  checkPermissions: () => t("remote.step.checkPermissions"),
  updateClient: () => t("remote.step.updateClient"),
  checkClock: () => t("remote.step.checkClock"),
  checkStorage: () => t("remote.step.checkStorage"),
};

const expanded = signal<Set<string>>(new Set());

function routeFlags(route: RouteView): string {
  const flags = [
    route.inUse ? t("remote.route.inUse") : null,
    route.learned ? t("remote.route.learned") : null,
    route.signInRefused ? t("remote.route.signInRefused") : null,
    route.lastOutcome?.cause && !route.inUse ? failureDetail(route.lastOutcome.cause) : null,
  ];
  return flags.filter((flag) => flag !== null).join(" · ");
}

function removeHint(env: EnvironmentView, route: RouteView): string | undefined {
  if (route.learned) return t("remote.route.learnedHint");
  return env.routes.length <= 1 ? t("remote.route.lastHint") : undefined;
}

function RouteLine(props: { env: EnvironmentView; route: RouteView; index: number }) {
  const flags = () => routeFlags(props.route);
  const removable = () => !props.route.learned && props.env.routes.length > 1;
  return (
    <View testID={`env-route-${props.route.id}`} class="min-h-7 flex-row items-center gap-2">
      <View class="min-w-0 flex-1">
        <Txt size="code" tone={props.route.inUse ? "1" : "2"} lines={1} shrink>
          {t("route.line", { network: props.route.connect ? t("route.connect") : networkNames[props.route.network](), origin: props.route.origin })}
        </Txt>
        <If when={flags()}>
          {(text) => <Txt size="small" tone={props.route.signInRefused ? "warning" : "3"} lines={1} shrink>{text()}</Txt>}
        </If>
      </View>
      <Menu label={t("remote.route.menu")} align="end" width="narrow"
        trigger={<MenuIconTrigger icon="more" size={24} label={t("remote.route.menu")} testID={`env-route-menu-${props.route.id}`} />}>
        <MenuItem label={t("remote.route.moveUp")} disabled={props.index === 0} onSelect={() => moveRoute(props.env, props.route, -1)} />
        <MenuItem label={t("remote.route.moveDown")} disabled={props.index === props.env.routes.length - 1} onSelect={() => moveRoute(props.env, props.route, 1)} />
        <MenuItem label={t("files.copyPath")} icon="copy" onSelect={() => copyText(props.route.origin)} />
        <MenuSeparator />
        <MenuItem
          label={t("remote.route.remove")}
          icon="trash"
          disabled={!removable()}
          description={removeHint(props.env, props.route)}
          testID={`env-route-remove-${props.route.id}`}
          onSelect={() => void removeRoute(props.env, props.route)}
        />
      </Menu>
    </View>
  );
}

function Diagnosis(props: { env: EnvironmentView }) {
  const diagnosis = () => (props.env.connection === "online" ? undefined : props.env.diagnosis ?? undefined);
  return (
    <If when={diagnosis()}>
      {(found) => (
        <View testID={`env-diagnosis-${props.env.envId}`} class="gap-0.5">
          <Txt size="small" tone="3">{t("remote.diagnosis")}</Txt>
          <Txt size="small" tone="2">
            {[
              found().cause ? failureDetail(found().cause ?? "unknown") : connectionDetail(props.env),
              found().failedHop ? t("remote.diag.hop", { hop: hopNames[found().failedHop ?? "socket"]() }) : null,
              found().retryAt ? t("remote.diag.retryIn", { duration: formatDuration(Math.max(0, (found().retryAt ?? 0) - Date.now())) }) : null,
            ].filter((part) => part !== null).join(" · ")}
          </Txt>
          <Each of={found().steps} key={(step) => step}>
            {(step) => <Txt size="small" tone="3">{t("remote.diag.step", { step: stepTexts[step()]() })}</Txt>}
          </Each>
        </View>
      )}
    </If>
  );
}

function RemoteBody(props: { env: EnvironmentView }) {
  const advertisedSsh = () => props.env.sshTargets[0];
  return (
    <View testID={`env-remote-body-${props.env.envId}`} class="gap-3 pl-0.5">
      <View class="gap-1">
        <View class="flex-row items-center gap-2">
          <Txt size="small" tone="3" grow>{t("remote.routes")}</Txt>
          <Button label={t("remote.route.add")} icon="plus" onPress={() => openAddRoute(props.env)} testID={`env-route-add-${props.env.envId}`} />
        </View>
        <Each of={props.env.routes} key={(route) => route.id}>
          {(route, index) => <RouteLine env={props.env} route={route()} index={index()} />}
        </Each>
      </View>
      <Diagnosis env={props.env} />
      <View class="gap-1">
        <Txt size="small" tone="3">{t("remote.ssh.title")}</Txt>
        <TextField
          testID={`env-ssh-${props.env.envId}`}
          label={t("remote.ssh.title")}
          placeholder={advertisedSsh() ? sshText(advertisedSsh()) : t("remote.ssh.placeholder")}
          value={props.env.sshAlias ?? ""}
          mono
          width="full"
          onCommit={(value) => saveSshAlias(props.env, value)}
        />
        <Txt size="small" tone="3">
          {advertisedSsh() ? t("remote.ssh.hintAdvertised", { host: sshText(advertisedSsh()) }) : t("remote.ssh.hint")}
        </Txt>
      </View>
      <If when={props.env.serverVersion}>
        {(version) => <Txt size="small" tone="3">{t("remote.version", { version: version() })}</Txt>}
      </If>
    </View>
  );
}

function sshText(target: { host: string; username?: string | null } | undefined): string {
  if (!target) return "";
  return target.username ? `${target.username}@${target.host}` : target.host;
}

function RemoteRow(props: { env: EnvironmentView }) {
  const open = () => expanded().has(props.env.envId);
  const retryable = () => props.env.enabled && props.env.connection !== "online" && props.env.connection !== "connecting";
  const name = () => environmentName(props.env);
  return (
    <Row
      entry={remoteEntry(props.env)}
      title={name()}
      testID={`env-remote-${props.env.envId}`}
      detail={
        <View class="gap-0.5">
          <View class="flex-row items-center gap-1.5">
            <Glyph kind={props.env.enabled ? remoteGlyphs[props.env.connection] : "idle"} />
            <Txt size="small" tone="3" lines={1} shrink testID={`env-remote-status-${props.env.envId}`}>
              {connectionDetail(props.env)}
            </Txt>
          </View>
        </View>
      }
      body={open() ? <RemoteBody env={props.env} /> : undefined}
    >
      <If when={retryable()}>
        <IconButton icon="refresh" size={26} iconSize={14} label={t("remote.retry")} onPress={() => retry(props.env)} testID={`env-remote-retry-${props.env.envId}`} />
      </If>
      <IconButton
        icon={props.env.pinned ? "unpin" : "pin"}
        size={26}
        iconSize={14}
        label={props.env.pinned ? t("env.unpinNamed", { name: name() }) : t("env.pinNamed", { name: name() })}
        onPress={() => togglePinned(props.env)}
        testID={`env-remote-pin-${props.env.envId}`}
      />
      <Switch
        testID={`env-remote-switch-${props.env.envId}`}
        label={props.env.enabled ? t("env.switchOffNamed", { name: name() }) : t("env.switchOnNamed", { name: name() })}
        checked={props.env.enabled}
        onChange={() => toggleEnabled(props.env)}
      />
      <IconButton
        icon={open() ? "chevron-down" : "chevron-right"}
        size={26}
        iconSize={14}
        label={open() ? t("remote.hideDetails") : t("remote.showDetails")}
        onPress={() => expanded.update((current) => toggled(current, props.env.envId))}
        testID={`env-remote-toggle-${props.env.envId}`}
      />
      <Menu label={t("remote.more")} align="end" width="narrow"
        trigger={<MenuIconTrigger icon="more" size={26} iconSize={16} label={t("remote.more")} testID={`env-remote-menu-${props.env.envId}`} />}>
        <MenuItem icon={props.env.pinned ? "unpin" : "pin"} label={props.env.pinned ? t("env.unpin") : t("env.pin")} onSelect={() => togglePinned(props.env)} />
        <MenuItem icon="rename" label={t("env.rename.action")} onSelect={() => openRenameDialog(props.env.envId)} testID={`env-remote-rename-${props.env.envId}`} />
        <MenuItem icon="plus" label={t("remote.route.add")} onSelect={() => openAddRoute(props.env)} />
        <MenuItem icon="copy" label={t("remote.copyDiagnostics")} onSelect={() => copyDiagnostics(props.env)} />
        <MenuSeparator />
        <MenuItem icon="trash" label={t("remote.forget.menu")} onSelect={() => void forget(props.env)} testID={`env-remote-forget-${props.env.envId}`} />
      </Menu>
    </Row>
  );
}

function statusLine(daemon: DaemonInfoView): string {
  return t("settings.env.statusLine", {
    version: daemon.daemonVersion,
    pid: daemon.pid,
    uptime: formatDuration(Date.now() - daemon.startedAt),
  });
}

function EnvironmentsGroup() {
  const cloud = useCloudEnvironments();
  const pinned = () => remoteEnvironments().filter((env) => env.pinned);
  const others = () => remoteEnvironments().filter((env) => !env.pinned);
  const empty = () => remoteEnvironments().length === 0 && cloud.notAdded().length === 0;
  const add = (
    <Target entry={rows.addRemote}>
      <Button variant="outline" icon="plus" label={rows.addRemote.label()} onPress={openPairDialog} testID="env-remote-add" />
    </Target>
  );
  return (
    <>
      <If when={pinned().length > 0}>
        <SettingGroup label={t("env.pinned")} testID="env-pinned-group" trailing={add}>
          <Each of={pinned()} key={(env) => env.envId}>
            {(env) => <RemoteRow env={env()} />}
          </Each>
        </SettingGroup>
      </If>
      <SettingGroup
        label={pinned().length > 0 ? t("env.others") : t("settings.group.remote")}
        testID="env-remote-group"
        trailing={pinned().length > 0 ? undefined : add}
      >
        <If when={!empty()} else={<Row entry={remoteNone} title={t("remote.none")} description={t("remote.noneHint")} testID="env-remote-empty" />}>
          <Each of={others()} key={(env) => env.envId}>
            {(env) => <RemoteRow env={env()} />}
          </Each>
          <Each of={cloud.notAdded()} key={(env) => env.envId}>
            {(env) => <CloudRow env={env()} />}
          </Each>
        </If>
      </SettingGroup>
    </>
  );
}

export function EnvironmentPage() {
  const connectionGlyph = (): GlyphKind => {
    if (localOnline()) return "success";
    return localEnvironment()?.connection === "connecting" ? "spin" : "destructive";
  };
  const connectionLine = () => {
    const state = localOnline() ? t("settings.env.online") : t("settings.env.offline");
    const daemon = currentDaemonInfo();
    return daemon ? t("settings.env.onlineLine", { state, detail: statusLine(daemon) }) : state;
  };
  const restartUnavailable = () => currentDaemonInfo()?.restartUnavailable;
  return (
    <View testID="settings-page-environment">
      <SettingsHeader title={t("settings.page.environment")} description={t("settings.environmentHint")} />
      <View class="pt-6">
        <SettingCard>
          <Row
            entry={rows.restart}
            title={t("settings.env.thisMac")}
            effect={restartUnavailable() ? failureText(restartUnavailable()) : undefined}
            detail={
              <View class="flex-row items-center gap-1.5">
                <Glyph kind={connectionGlyph()} />
                <Txt size="small" tone="3" lines={1} shrink testID="env-status">
                  {connectionLine()}
                </Txt>
              </View>
            }
          >
            <Button
              variant="outline"
              icon="refresh"
              label={t("settings.env.restart")}
              disabled={!isLive() || restartingDaemon() || Boolean(restartUnavailable())}
              busy={restartingDaemon()}
              onPress={restartLocalDaemon}
              testID="env-restart"
            />
          </Row>
        </SettingCard>
      </View>
      <EnvironmentsGroup />
      <If when={currentDaemonInfo()}>
        {(daemon) => (
          <>
            <SettingGroup label={t("settings.group.paths")}>
              <PathRow entry={rows.dataDir} path={daemon().home} testID="env-path-home" />
              <If when={daemon().settingsPath}>
                <PathRow entry={rows.file} path={daemon().settingsPath} />
              </If>
              <PathRow entry={rows.database} path={daemon().databasePath} />
              <If when={daemon().logPath}>
                <PathRow entry={rows.logs} path={daemon().logPath} />
              </If>
              <PathRow entry={rows.socket} path={daemon().socket} reveal={false} />
            </SettingGroup>
            <If when={daemon().shellPath}>
              <SettingGroup label={t("settings.group.shell")}>
                <Row entry={rows.shell} description={t("settings.env.shellPathHint")}>
                  <IconButton icon="copy" size={26} iconSize={14} label={t("settings.env.copy")} onPress={() => copyText(daemon().shellPath)} />
                </Row>
                <SettingBlock>
                  <Txt size="code" tone="2">
                    {daemon().shellPath.split(":").join(":​")}
                  </Txt>
                </SettingBlock>
              </SettingGroup>
            </If>
          </>
        )}
      </If>
      <SettingGroup label={t("settings.group.power")}>
        <SwitchRow
          entry={rows.keepAwake}
          description={t("settings.env.keepAwakeHint")}
          testID="setting-keep-awake"
          checked={settings().keepAwake}
          disabled={!isLive()}
          save={(checked) => saveMaintenance({ keepAwake: checked })}
        />
      </SettingGroup>
    </View>
  );
}
