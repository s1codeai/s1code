import { resource, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { clause } from "../../i18n/format";
import { desktopText } from "../../i18n/locale";
import { bridged } from "../../lib/reactive";
import { answered, connectionDetail, needsReconnect } from "../../shared/connection";
import { failureText } from "../../shared/failures";
import { machineName } from "../../shared/names";
import { agentsIn, hasPermission, isLive, localEnvironment, localOnline, LOCAL, settings, workspacesIn } from "../../store/session";
import { recovering } from "../../store/recovery";
import { deviceCode } from "../../store/connect";
import { saveMaintenance } from "../../store/settings";
import type { EnvironmentView, RecoveryStep, RemoteFailure } from "../../store/types";
import { Button } from "../../ui/Button";
import { Glyph, type GlyphKind } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { isNarrow } from "../../ui/layout";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { HeadEnd, SettingGroup, SettingRow } from "../../ui/Setting";
import { TextField } from "../../ui/TextField";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { startProjectIn } from "../newthread/actions";
import { currentDaemonInfo, restartingDaemon, restartLocalDaemon } from "../settings/daemon";
import { openSetting } from "../settings/navigation";
import { LinkRow, Row, settingText, type SettingsLocale, SwitchRow, Target } from "../settings/rows";
import { UpdateSubtitle } from "../updates/SettingsUpdates";
import type { PeerLists } from "./map/peerLines";
import { DeviceAccess, useHostAccess } from "./Access";
import { refreshAccess } from "./accessRevision";
import { AgentAccess } from "./AgentAccess";
import { askAgain, canRetry, copyDiagnostics, forget, openSignInAgain, retry, saveSshAlias, sshAvailable, toggleEnabled, togglePinned } from "./actions";
import { restartingHere } from "./connectHost";
import { Connections } from "./Connections";
import { machineIcon } from "./map/machineLink";
import { ConnectionPermissions } from "./Permissions";
import { agentsText, canAsk, isBarred, isRetrying, signInRecovery } from "./presentation";
import { RemoteStatus } from "./RemoteStatus";
import { openRenameDialog } from "./RenameDialog";
import { ComputerRole } from "./Sharing";

const rows = {
  keepAwake: settingText("settings.env.keepAwake", { envId: LOCAL }),
  editor: settingText("remote.ssh.title", { keywords: ["vscode", "cursor", "zed", "ssh"] }),
};

export const machineRows = (env?: EnvironmentView) => [
  ...(localEnvironment() ? [rows.keepAwake] : []),
  ...(env?.kind === "remote" && sshAvailable() ? [rows.editor] : []),
];

export const machineEntry = (env: EnvironmentView) => settingText("settings.page.machines", {
  scope: env.envId, envId: env.envId, label: machineName(env),
  aliases: ["env.rename.action", ...(env.envId === LOCAL ? ["settings.env.restart", (locale: SettingsLocale) => desktopText("settings.env.thisMac", locale)] : [])],
});

const links = { agents: settingText("machines.agentsHere"), worktrees: settingText("machines.worktreesHere") };

const stepTexts: Record<RecoveryStep, () => string> = {
  checkHost: () => t("remote.step.checkHost"),
  pairAgain: () => t("remote.step.pairAgain"),
  checkPermissions: () => t("remote.step.checkPermissions"),
  updateClient: () => t("remote.step.updateClient"),
  checkClock: () => t("remote.step.checkClock"),
  checkStorage: () => t("remote.step.checkStorage"),
};

function signInWay(env: EnvironmentView): { way: "ssh" | "link"; host?: string } {
  const direct = env.routes.filter((route) => !route.connect);
  const refused = direct.find((route) => route.signInRefused) ?? direct[0];
  return refused?.network === "ssh" && sshAvailable() ? { way: "ssh", host: refused.origin } : { way: "link" };
}

function SignInHelp(props: { env: EnvironmentView; pair: boolean }) {
  const hint = () => {
    if (!props.pair) return t("remote.connectSignInHint");
    return signInWay(props.env).way === "ssh" ? t("remote.ssh.againHint") : t("remote.pair.againHint", { name: machineName(props.env) });
  };
  return (
    <SettingRow
      title={isBarred(props.env) ? t("remote.removedHelp") : t("remote.signInHelp")}
      detail={<Txt size="small" tone="3">{hint()}</Txt>}
      testID={`env-diagnosis-${props.env.envId}`}
    >
      <If when={props.pair}>
        <Button variant="outline" label={t("ways.signIn")} testID={`env-pair-again-${props.env.envId}`}
          onPress={() => openSignInAgain(props.env.envId, signInWay(props.env))} />
      </If>
    </SettingRow>
  );
}

const answerHints: Partial<Record<RemoteFailure, (code: string | null | undefined) => string>> = {
  approvalPending: (code) => code ? t("remote.step.allow", { code }) : t("remote.step.allowThere"),
  deviceRemoved: () => t("remote.step.ask"),
  requestDenied: () => t("remote.step.ask"),
  sharingOff: () => t("remote.step.openThere"),
  notLinked: () => t("remote.step.openThere"),
};

const recoveryHint = (env: EnvironmentView, code: string | null | undefined) => {
  const answer = answered(env);
  if (signInRecovery(env)) return undefined;
  if (answer) return answerHints[answer]?.(code);
  const step = env.enabled && env.connection !== "online" ? env.diagnosis?.step : undefined;
  return step ? stepTexts[step]() : undefined;
};

function sshText(target: { host: string; username?: string | null } | undefined): string {
  if (!target) return "";
  return target.username ? `${target.username}@${target.host}` : target.host;
}

function LocalStatus(props: { env: EnvironmentView }) {
  const glyph = (): GlyphKind => {
    if (restartingDaemon() || recovering[props.env.connection]) return "spin";
    return props.env.connection === "online" ? "success" : "destructive";
  };
  const trouble = () => restartingDaemon() || props.env.connection === "online" ? undefined : clause(connectionDetail(props.env));
  const text = () => restartingDaemon() ? t("settings.env.restarting") : trouble() ?? t("settings.env.online");
  return (
    <View class="h-4.5 min-w-0 flex-row items-center gap-1" tooltip={trouble() ? <Tip label={trouble() ?? ""} placement="top" /> : undefined}>
      <Glyph kind={glyph()} />
      <If when={machineName(props.env) !== desktopText("env.local")}>
        <Txt size="small" tone="3" lines={1}>{desktopText("env.local")} {t("list.dot")}</Txt>
      </If>
      <Txt size="small" tone="3" lines={1} shrink testID="env-status">{text()}</Txt>
      <If when={!trouble()}><UpdateSubtitle envId={LOCAL} version /></If>
    </View>
  );
}

function MachineMenu(props: { env: EnvironmentView }) {
  const local = () => props.env.envId === LOCAL;
  const blocked = () => !isLive() || !localOnline() || restartingDaemon() || Boolean(currentDaemonInfo()?.restartUnavailable);
  return (
    <Menu label={t("remote.more")} align="end"
      trigger={<MenuIconTrigger icon="more" label={t("remote.more")} testID={`env-remote-menu-${props.env.envId}`} />}>
      <MenuItem icon="rename" label={t("env.rename.action")} disabled={props.env.renameBlocked != null} onSelect={() => openRenameDialog(props.env.envId)} testID={`env-remote-rename-${props.env.envId}`} />
      <MenuItem icon={props.env.pinned ? "unpin" : "pin"} label={props.env.pinned ? t("env.unpin") : t("env.pin")} onSelect={() => togglePinned(props.env)} testID={`env-remote-pin-${props.env.envId}`} />
      <If when={!local()} else={
        <MenuItem icon="refresh" label={t("settings.env.restart")} disabled={blocked()} onSelect={restartLocalDaemon} testID="env-restart" />
      }>
        <MenuItem icon="copy" label={t("remote.copyDiagnostics")} onSelect={() => copyDiagnostics(props.env)} />
        <MenuSeparator />
        <If when={props.env.enabled}>
          <MenuItem label={t("machines.turnOff")} description={t("machines.turnOffHint")} onSelect={() => toggleEnabled(props.env)} testID={`env-remote-switch-${props.env.envId}`} />
        </If>
        <MenuItem icon="trash" label={t("remote.forget.menu")} onSelect={() => void forget(props.env)} testID={`env-remote-forget-${props.env.envId}`} />
      </If>
    </Menu>
  );
}

function Actions(props: { env: EnvironmentView }) {
  const remote = () => props.env.envId !== LOCAL;
  const connecting = () => props.env.connection === "connecting";
  return (
    <View class="shrink-0 flex-row items-center gap-1.5">
      <If when={remote() && hasPermission(props.env.envId, "operate") && workspacesIn(props.env.envId).length === 0}>
        <Button variant="outline" label={t("new.addProject")} onPress={() => startProjectIn(props.env.envId)} testID="machine-add-project" />
      </If>
      <If when={remote() && props.env.enabled && props.env.connection !== "online"}>
        <If when={canAsk(props.env)} else={
          <If when={!isBarred(props.env)}>
            <Button variant="outline" label={t("remote.retry")} busy={connecting()} disabled={connecting()} onPress={() => retry(props.env)} testID={`env-remote-retry-${props.env.envId}`} />
          </If>
        }>
          <Button variant="outline" label={t("remote.request")} onPress={() => askAgain(props.env)} testID={`env-remote-request-${props.env.envId}`} />
        </If>
      </If>
      <If when={!remote() && needsReconnect(props.env) && canRetry(props.env)}>
        <Button variant="outline" label={t("remote.retry")} onPress={() => retry(props.env)} testID="local-retry" />
      </If>
      <If when={remote() && !props.env.enabled}>
        <Button variant="solid" label={t("machines.turnOn")} onPress={() => toggleEnabled(props.env)} testID={`env-remote-switch-${props.env.envId}`} />
      </If>
      <HeadEnd><MachineMenu env={props.env} /></HeadEnd>
    </View>
  );
}

function OnThisMachine(props: { env: EnvironmentView; children?: JSX.Element }) {
  const local = () => props.env.envId === LOCAL;
  const online = () => props.env.connection === "online";
  const ready = () => agentsIn(props.env.envId).filter((agent) => agent.available).length;
  return (
    <If when={local() || online()}>
      <SettingGroup label={t("machines.onIt")}>
        <If when={online()}>
          <LinkRow entry={links.agents} detail={agentsText(ready())} onPress={() => openSetting("agents")} testID="machine-agents" />
          <LinkRow entry={links.worktrees} onPress={() => openSetting("worktrees", undefined, undefined, { kind: "worktreeList" })} testID="machine-worktrees" />
        </If>
        <If when={!local() && online() && sshAvailable()}>
          <Row entry={rows.editor} description={t("remote.ssh.hint")}>
            <TextField testID={`env-ssh-${props.env.envId}`} label={rows.editor.label()} width="small"
              placeholder={sshText(props.env.sshTargets[0]) || t("remote.ssh.placeholder")}
              value={props.env.sshAlias ?? ""} mono onCommit={(value) => saveSshAlias(props.env, value)} />
          </Row>
        </If>
        {props.children}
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
  const env = bridged(() => props.env, () => restartingHere(props.env.envId));
  const envId = () => env().envId;
  const remote = () => envId() !== LOCAL;
  const stopped = () => remote() ? undefined : currentDaemonInfo()?.restartUnavailable;
  const access = useHostAccess(env);
  const code = resource(() => answered(env()) === "approvalPending", deviceCode);
  const hint = () => recoveryHint(env(), code());
  const refreshAll = () => {
    refreshAccess();
    props.directory.refresh();
  };
  return (
    <View testID="env-map-details">
      <Target entry={machineEntry(env())}>
        <View class="flex-row flex-wrap items-center gap-x-3 gap-y-2 pt-6" testID={`env-remote-${envId()}`}>
          <Icon name={machineIcon(env())} size={18} tone="3" />
          <View class="min-w-40 flex-1 gap-0.5">
            <Txt size="title" weight="medium" lines={1}>{machineName(env())}</Txt>
            <If when={remote()} else={<LocalStatus env={env()} />}>
              <RemoteStatus env={env()} hint={hint()} trailing={<UpdateSubtitle envId={envId()} version stacked={isNarrow()} />} />
            </If>
            <If when={isRetrying(env()) ? undefined : hint()}>
              {(text) => <Txt size="small" tone="3" testID={`env-diagnosis-${envId()}`}>{text()}</Txt>}
            </If>
          </View>
          <Actions env={env()} />
        </View>
      </Target>
      <If when={signInRecovery(env())}>
        {(recovery) => <SettingGroup><SignInHelp env={env()} pair={recovery() === "pair"} /></SettingGroup>}
      </If>
      <If when={stopped()}>{(reason) => <View class="px-3 pt-2"><Txt size="small" tone="4">{failureText(reason())}</Txt></View>}</If>
      <If when={!remote()}><ComputerRole access={access} /></If>
      <Connections env={env()} access={access.view()} />
      <If when={remote() && env().permissions?.level && env().permissions?.level !== "standard"}>
        <SettingGroup><ConnectionPermissions env={env()} /></SettingGroup>
      </If>
      <If when={!remote()}><DeviceAccess env={env()} access={access} /></If>
      <AgentAccess env={env()} access={access} directory={props.directory} refresh={refreshAll} />
      <OnThisMachine env={env()}>
        <If when={remote()}><DeviceAccess env={env()} access={access} /></If>
      </OnThisMachine>
    </View>
  );
}
