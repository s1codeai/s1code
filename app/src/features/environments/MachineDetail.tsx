import { View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { desktopText } from "../../i18n/locale";
import { activeRoute, connectionDetail, failureDetail, needsReconnect } from "../../shared/connection";
import { copyText } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { machineName } from "../../shared/names";
import { agentsIn, hasPermission, isLive, localEnvironment, localOnline, LOCAL, settings, workspacesIn } from "../../store/session";
import { saveMaintenance } from "../../store/settings";
import type { ConnectionHop, EnvironmentView, RecoveryStep, RouteView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Glyph, type GlyphKind } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { AddRow, HeadEnd, RowEnd, SettingBlock, SettingGroup, SettingRow } from "../../ui/Setting";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import type { Tone } from "../../ui/styles";
import { addProjectIn } from "../newthread/actions";
import { currentDaemonInfo, restartingDaemon, restartLocalDaemon } from "../settings/daemon";
import { openSetting, targetRow } from "../settings/navigation";
import { SettingDisclosure } from "../settings/SettingDisclosure";
import { LinkRow, settingText, SwitchRow, Target } from "../settings/rows";
import { UpdateSubtitle } from "../updates/SettingsUpdates";
import type { PeerLists } from "./map/peerLines";
import { MachineAccess } from "./Access";
import { copyDiagnostics, forget, moveRoute, openAddRoute, pairRequest, removeRoute, retry, saveSshAlias, sshAvailable, toggleEnabled, togglePinned } from "./actions";
import { LocalConnectionIssue } from "./LocalEnvironment";
import { machineIcon } from "./map/machineLink";
import { ConnectionPermissions } from "./Permissions";
import { routeNetworkName, signInRecovery } from "./presentation";
import { RemoteStatus } from "./RemoteStatus";
import { openRenameDialog } from "./RenameDialog";

const rows = {
  restart: settingText("settings.env.restart", { envId: LOCAL, aliases: [(locale) => desktopText("settings.env.thisMac", locale)] }),
  keepAwake: settingText("settings.env.keepAwake", { envId: LOCAL }),
};

export const machineRows = (env?: EnvironmentView) => [
  ...(localEnvironment() ? Object.values(rows) : []),
  ...(env?.kind === "remote" ? [routeEntry(env)] : []),
];

const routeEntry = (env: EnvironmentView) => settingText("machines.routes", {
  scope: env.envId, envId: env.envId, aliases: ["remote.route.add", "machines.reach", ...(sshAvailable() ? ["remote.ssh.title"] : [])],
});

export const machineEntry = (env: EnvironmentView) => settingText("settings.page.machines", {
  scope: env.envId, envId: env.envId, label: machineName(env),
  aliases: ["env.rename.action"],
});

const links = { agents: settingText("machines.agentsHere"), worktrees: settingText("machines.worktreesHere") };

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

function routeFlags(route: RouteView): string {
  const cause = route.signInRefused ? "authentication" : route.lastOutcome?.cause;
  const flags = [
    route.inUse ? t("remote.route.inUse") : null,
    route.learned ? t("remote.route.learned") : null,
    cause && !route.inUse ? failureDetail(cause) : null,
  ];
  return flags.filter((flag) => flag !== null).join(" · ");
}

function removeHint(env: EnvironmentView, route: RouteView): string | undefined {
  if (route.learned) return t("remote.route.learnedHint");
  return env.routes.length <= 1 ? t("remote.route.lastHint") : undefined;
}

function RouteRow(props: { env: EnvironmentView; route: RouteView; index: number }) {
  const state = () => routeFlags(props.route) || (props.env.enabled ? t("env.map.standby") : "");
  const removable = () => !props.route.learned && props.env.routes.length > 1;
  return (
    <SettingRow dense title={routeNetworkName(props.route)} testID={`env-route-${props.route.id}`}>
      <View class="max-w-80"><Txt size="small" tone={routeTone(props.route)} lines={1}>{state()}</Txt></View>
      <RowEnd><Menu label={t("remote.route.menu")} align="end"
        trigger={<MenuIconTrigger icon="more" label={t("remote.route.menu")} testID={`env-route-menu-${props.route.id}`} />}>
        <MenuItem label={t("remote.route.moveUp")} disabled={props.index === 0} onSelect={() => moveRoute(props.env, props.route, -1)} />
        <MenuItem label={t("remote.route.moveDown")} disabled={props.index === props.env.routes.length - 1} onSelect={() => moveRoute(props.env, props.route, 1)} />
        <MenuItem label={t("remote.route.copy")} icon="copy" onSelect={() => copyText(props.route.origin, "address")} testID={`env-route-copy-${props.route.id}`} />
        <MenuSeparator />
        <MenuItem
          label={t("remote.route.remove")}
          icon="trash"
          disabled={!removable()}
          description={removeHint(props.env, props.route)}
          testID={`env-route-remove-${props.route.id}`}
          onSelect={() => void removeRoute(props.env, props.route)}
        />
      </Menu></RowEnd>
    </SettingRow>
  );
}

function routeTone(route: RouteView): Tone {
  if (route.signInRefused) return "warning";
  return route.inUse ? "success" : "3";
}

function SignInHelp(props: { env: EnvironmentView; pair: boolean }) {
  return (
    <SettingRow
      title={t("remote.signInHelp")}
      detail={<Txt size="small" tone="3">
        {props.pair ? t("remote.pair.againHint", { name: machineName(props.env) }) : t("remote.connectSignInHint")}
      </Txt>}
      testID={`env-diagnosis-${props.env.envId}`}
    >
      <If when={props.pair}>
        <Button variant="outline" label={t("remote.pair.again")} testID={`env-pair-again-${props.env.envId}`}
          onPress={() => pairRequest.set({ expected: props.env.envId })} />
      </If>
    </SettingRow>
  );
}

function Diagnosis(props: { env: EnvironmentView }) {
  const diagnosis = () => (props.env.enabled && props.env.connection !== "online" ? props.env.diagnosis ?? undefined : undefined);
  return (
    <If when={signInRecovery(props.env)} else={
      <If when={diagnosis()}>
        {(found) => <SettingGroup><SettingBlock>
          <View testID={`env-diagnosis-${props.env.envId}`} class="gap-0.5">
            <Txt size="small" tone="3">{t("remote.diagnosis")}</Txt>
            <Txt size="small" tone="2">
              {[
                found().cause ? failureDetail(found().cause ?? "unknown") : connectionDetail(props.env),
                found().failedHop ? t("remote.diag.hop", { hop: hopNames[found().failedHop ?? "socket"]() }) : null,
              ].filter((part) => part !== null).join(" · ")}
            </Txt>
            <Each of={found().steps} key={(step) => step}>
              {(step) => <Txt size="small" tone="3">{t("remote.diag.step", { step: stepTexts[step()]() })}</Txt>}
            </Each>
          </View>
        </SettingBlock></SettingGroup>}
      </If>
    }>
      {(recovery) => <SettingGroup><SignInHelp env={props.env} pair={recovery() === "pair"} /></SettingGroup>}
    </If>
  );
}

function sshText(target: { host: string; username?: string | null } | undefined): string {
  if (!target) return "";
  return target.username ? `${target.username}@${target.host}` : target.host;
}

function Routes(props: { env: EnvironmentView }) {
  const advertised = () => props.env.sshTargets[0];
  const entry = () => routeEntry(props.env);
  const summary = () => {
    const selected = activeRoute(props.env);
    return selected ? [routeNetworkName(selected), t("remote.route.inUse")].join(" · ") : t("machines.routesHint");
  };
  const offline = () => props.env.enabled && !!props.env.failure && props.env.connection !== "online";
  return (
    <SettingGroup label={t("machines.reach")} testID={`env-remote-body-${props.env.envId}`}>
      <If when={props.env.connection === "online" || props.env.permissions}><ConnectionPermissions env={props.env} /></If>
      <Target entry={entry()}>
        <SettingDisclosure title={entry().label()} detail={summary()} testID={`env-connection-options-${props.env.envId}`}
          targeted={targetRow() === entry().id || offline()}>
          <Each of={props.env.routes} key={(route) => route.id}>
            {(route, index) => <RouteRow env={props.env} route={route()} index={index()} />}
          </Each>
          <SettingRow dense title={t("remote.ssh.title")}>
            <TextField testID={`env-ssh-${props.env.envId}`} label={t("remote.ssh.title")}
              placeholder={advertised() ? sshText(advertised()) : t("remote.ssh.placeholder")}
              value={props.env.sshAlias ?? ""} mono onCommit={(value) => saveSshAlias(props.env, value)} />
          </SettingRow>
          <AddRow label={t("remote.route.add")} onPress={() => openAddRoute(props.env)} testID={`env-route-add-${props.env.envId}`} />
        </SettingDisclosure>
      </Target>
    </SettingGroup>
  );
}

function LocalStatus(props: { env: EnvironmentView }) {
  const glyph = (): GlyphKind => {
    if (restartingDaemon() || props.env.connection === "connecting") return "spin";
    return props.env.connection === "online" ? "success" : "destructive";
  };
  const text = () => {
    if (restartingDaemon()) return t("settings.env.restarting");
    return props.env.connection === "online" ? t("settings.env.online") : t("settings.env.offline");
  };
  return (
    <View class="h-4.5 min-w-0 flex-row items-center gap-1">
      <Glyph kind={glyph()} />
      <If when={machineName(props.env) !== desktopText("env.local")}>
        <Txt size="small" tone="3" lines={1}>{desktopText("env.local")} {t("list.dot")}</Txt>
      </If>
      <Txt size="small" tone="3" lines={1} testID="env-status">{text()}</Txt>
      <UpdateSubtitle envId={LOCAL} version />
    </View>
  );
}

function MachineMenu(props: { env: EnvironmentView }) {
  const local = () => props.env.envId === LOCAL;
  return (
    <Menu label={t("remote.more")} align="end"
      trigger={<MenuIconTrigger icon="more" label={t("remote.more")} testID={`env-remote-menu-${props.env.envId}`} />}>
      <MenuItem icon={props.env.pinned ? "unpin" : "pin"} label={props.env.pinned ? t("env.unpin") : t("env.pin")} onSelect={() => togglePinned(props.env)} testID={`env-remote-pin-${props.env.envId}`} />
      <If when={!local()}>
        <If when={props.env.enabled}>
          <MenuItem label={t("machines.turnOff")} onSelect={() => toggleEnabled(props.env)} testID={`env-remote-switch-${props.env.envId}`} />
        </If>
        <MenuItem icon="copy" label={t("remote.copyDiagnostics")} onSelect={() => copyDiagnostics(props.env)} />
        <MenuSeparator />
        <MenuItem icon="trash" label={t("remote.forget.menu")} onSelect={() => void forget(props.env)} testID={`env-remote-forget-${props.env.envId}`} />
      </If>
    </Menu>
  );
}

function Actions(props: { env: EnvironmentView }) {
  const retryable = () => props.env.enabled && props.env.connection !== "online";
  const blocked = () => currentDaemonInfo()?.restartUnavailable;
  return (
    <View class="shrink-0 flex-row items-center gap-1.5">
      <If when={props.env.envId === LOCAL} else={
        <>
          <If when={hasPermission(props.env.envId, "operate") && workspacesIn(props.env.envId).length === 0}>
            <Button variant="outline" label={t("new.addProject")} onPress={() => addProjectIn(props.env.envId)} testID="machine-add-project" />
          </If>
          <If when={retryable()}>
            <Button variant="outline" label={t("remote.retry")} busy={props.env.connection === "connecting"} disabled={props.env.connection === "connecting"} onPress={() => retry(props.env)} testID={`env-remote-retry-${props.env.envId}`} />
          </If>
          <If when={!props.env.enabled}>
            <Button variant="outline" label={t("machines.turnOn")} onPress={() => toggleEnabled(props.env)} testID={`env-remote-switch-${props.env.envId}`} />
          </If>
        </>
      }>
        <Target entry={rows.restart}>
          <Button variant="outline" label={rows.restart.label()} testID="env-restart" onPress={restartLocalDaemon} busy={restartingDaemon()}
            disabled={!isLive() || !localOnline() || restartingDaemon() || Boolean(blocked())} />
        </Target>
      </If>
      <Button variant="outline" label={t("env.rename.action")} disabled={props.env.renameBlocked != null} onPress={() => openRenameDialog(props.env.envId)} testID={`env-remote-rename-${props.env.envId}`} />
      <HeadEnd><MachineMenu env={props.env} /></HeadEnd>
    </View>
  );
}

function OnThisMachine(props: { env: EnvironmentView }) {
  const local = () => props.env.envId === LOCAL;
  const online = () => props.env.connection === "online";
  const ready = () => agentsIn(props.env.envId).filter((agent) => agent.available).length;
  return (
    <If when={local() || online()}>
      <SettingGroup label={t("machines.onIt")}>
        <If when={online()}>
          <LinkRow entry={links.agents} detail={tn("machines.agents", ready())} onPress={() => openSetting("agents")} testID="machine-agents" />
          <LinkRow entry={links.worktrees} onPress={() => openSetting("worktrees", undefined, undefined, { kind: "worktreeList" })} testID="machine-worktrees" />
        </If>
        <If when={local()}>
          <SwitchRow
            entry={rows.keepAwake}
            description={t("settings.env.keepAwakeHint")}
            testID="setting-keep-awake"
            checked={settings().keepAwake}
            disabled={!localOnline()}
            save={(checked) => saveMaintenance({ keepAwake: checked }, LOCAL)}
          />
        </If>
      </SettingGroup>
    </If>
  );
}

export function MachineDetail(props: { env: EnvironmentView; directory: PeerLists }) {
  const remote = () => props.env.envId !== LOCAL;
  const stopped = () => remote() ? undefined : currentDaemonInfo()?.restartUnavailable;
  return (
    <View testID="env-map-details">
      <Target entry={machineEntry(props.env)}>
        <View class="flex-row flex-wrap items-center gap-x-3 gap-y-2 pt-6" testID={`env-remote-${props.env.envId}`}>
          <Icon name={machineIcon(props.env)} size={18} tone="3" />
          <View class="min-w-40 flex-1 gap-0.5">
            <Txt size="title" weight="medium" lines={1}>{machineName(props.env)}</Txt>
            <If when={remote()} else={<LocalStatus env={props.env} />}>
              <RemoteStatus env={props.env} trailing={<UpdateSubtitle envId={props.env.envId} version />} />
            </If>
          </View>
          <Actions env={props.env} />
        </View>
      </Target>
      <Diagnosis env={props.env} />
      <If when={!remote() && needsReconnect(props.env)}>
        <SettingGroup><SettingBlock><LocalConnectionIssue /></SettingBlock></SettingGroup>
      </If>
      <If when={stopped()}>{(reason) => <View class="px-3 pt-2"><Txt size="small" tone="4">{failureText(reason())}</Txt></View>}</If>
      <If when={remote()}><Routes env={props.env} /></If>
      <MachineAccess env={props.env} directory={props.directory} />
      <OnThisMachine env={props.env} />
    </View>
  );
}
