import { signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { Chevron } from "../../ui/motion";
import { connectionDetail, failureDetail } from "../../shared/connection";
import { copyText } from "../../shared/feedback";
import { environmentName } from "../../shared/names";
import type { ConnectionHop, EnvironmentView, RecoveryStep, RouteView } from "../../store/types";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Switch } from "../../ui/Switch";
import { TextField } from "../../ui/TextField";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import type { Tone } from "../../ui/styles";
import { copyDiagnostics, forget, moveRoute, openAddRoute, removeRoute, retry, saveSshAlias, toggleEnabled, togglePinned } from "./actions";
import { openSharing } from "../settings/navigation";
import { isUnlinked, routeNetworkName } from "./presentation";
import { ConnectionPermissions } from "./Permissions";
import { openRenameDialog } from "./RenameDialog";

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
      <View class="w-[104px] shrink-0">
        <Txt size="small" tone={props.route.inUse ? "1" : "2"} lines={1}>{routeNetworkName(props.route)}</Txt>
      </View>
      <View class="min-w-0 flex-1">
        <If when={flags()}>
          {(text) => <Txt size="small" tone={routeTone(props.route)} lines={1} shrink>{text()}</Txt>}
        </If>
      </View>
      <Menu label={t("remote.route.menu")} align="end" width="narrow"
        trigger={<MenuIconTrigger icon="more" size={24} iconSize={14} label={t("remote.route.menu")} testID={`env-route-menu-${props.route.id}`} />}>
        <MenuItem label={t("remote.route.moveUp")} disabled={props.index === 0} onSelect={() => moveRoute(props.env, props.route, -1)} />
        <MenuItem label={t("remote.route.moveDown")} disabled={props.index === props.env.routes.length - 1} onSelect={() => moveRoute(props.env, props.route, 1)} />
        <MenuItem label={t("remote.route.copy")} icon="copy" onSelect={() => copyText(props.route.origin)} testID={`env-route-copy-${props.route.id}`} />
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

function routeTone(route: RouteView): Tone {
  if (route.signInRefused) return "warning";
  return route.inUse ? "success" : "3";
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

export function RemoteBody(props: { env: EnvironmentView }) {
  const advertisedSsh = () => props.env.sshTargets[0];
  const advanced = signal(false);
  return (
    <View testID={`env-remote-body-${props.env.envId}`} class="gap-3">
      <View class="gap-0.5">
        <View class="flex-row items-center gap-2">
          <Txt size="small" tone="3" grow>{t("remote.routes")}</Txt>
          <Button label={t("remote.route.add")} icon="plus" onPress={() => openAddRoute(props.env)} testID={`env-route-add-${props.env.envId}`} />
        </View>
        <Each of={props.env.routes} key={(route) => route.id}>
          {(route, index) => <RouteLine env={props.env} route={route()} index={index()} />}
        </Each>
      </View>
      <Diagnosis env={props.env} />
      <ConnectionPermissions env={props.env} />
      <View class="gap-1">
        <Pressable shape="chip" label={t("remote.advanced")} expanded={advanced()} onPress={() => advanced.update((open) => !open)} testID={`env-advanced-${props.env.envId}`}>
          <View class="flex-row items-center gap-1">
            <Txt size="small" tone="3">{t("remote.advanced")}</Txt>
            <Chevron open={advanced()} size={12} tone="3" />
          </View>
        </Pressable>
        <If when={advanced()}>
          <View class="flex-row flex-wrap items-center gap-x-3 gap-y-1">
            <View class="min-w-[140px] flex-1">
              <Txt size="small" tone="3" lines={1}>{t("remote.ssh.title")}</Txt>
            </View>
            <TextField
              testID={`env-ssh-${props.env.envId}`}
              label={t("remote.ssh.title")}
              placeholder={advertisedSsh() ? sshText(advertisedSsh()) : t("remote.ssh.placeholder")}
              value={props.env.sshAlias ?? ""}
              mono
              onCommit={(value) => saveSshAlias(props.env, value)}
            />
          </View>
        </If>
      </View>
    </View>
  );
}

function sshText(target: { host: string; username?: string | null } | undefined): string {
  if (!target) return "";
  return target.username ? `${target.username}@${target.host}` : target.host;
}

export function RemoteActions(props: { env: EnvironmentView; children?: JSX.Element; details?: boolean }) {
  const name = () => environmentName(props.env);
  const connecting = () => props.env.connection === "connecting";
  const retryable = () => props.env.enabled && props.env.connection !== "online" && (props.details || !connecting());
  return (
    <>
      <If when={retryable()}>
        <If when={props.details} else={
          <IconButton icon="refresh" size={26} iconSize={14} label={t("remote.retry")} onPress={() => retry(props.env)} testID={`env-remote-retry-${props.env.envId}`} />
        }>
          <Button variant="outline" icon="refresh" label={t("remote.retry")} disabled={connecting()} onPress={() => retry(props.env)} testID={`env-remote-retry-${props.env.envId}`} />
        </If>
      </If>
      <Switch
        testID={`env-remote-switch-${props.env.envId}`}
        label={props.env.enabled ? t("env.switchOffNamed", { name: name() }) : t("env.switchOnNamed", { name: name() })}
        checked={props.env.enabled}
        onChange={() => toggleEnabled(props.env)}
      />
      {props.children}
      <Menu label={t("remote.more")} align="end" width="narrow"
        trigger={<MenuIconTrigger icon="more" size={26} iconSize={14} label={t("remote.more")} testID={`env-remote-menu-${props.env.envId}`} />}>
        <MachineMenuItems env={props.env} />
        <MenuItem icon="plus" label={t("remote.route.add")} onSelect={() => openAddRoute(props.env)} />
        <MenuItem icon="copy" label={t("remote.copyDiagnostics")} onSelect={() => copyDiagnostics(props.env)} />
        <MenuSeparator />
        <MenuItem icon="trash" label={t("remote.forget.menu")} onSelect={() => void forget(props.env)} testID={`env-remote-forget-${props.env.envId}`} />
      </Menu>
    </>
  );
}

export function MachineMenuItems(props: { env: EnvironmentView }) {
  return (
    <>
      <MenuItem icon={props.env.pinned ? "unpin" : "pin"} label={props.env.pinned ? t("env.unpin") : t("env.pin")} onSelect={() => togglePinned(props.env)} testID={`env-remote-pin-${props.env.envId}`} />
      <MenuItem icon="rename" label={t("env.rename.action")} disabled={props.env.renameBlocked != null} onSelect={() => openRenameDialog(props.env.envId)} testID={`env-remote-rename-${props.env.envId}`} />
      <MenuItem icon="shield" label={t("settings.page.sharing")} disabled={props.env.connection !== "online" || props.env.permissions?.accessRead === false} onSelect={() => openSharing(props.env.envId)} testID={`env-remote-sharing-${props.env.envId}`} />
    </>
  );
}

export function RemoveUnlinked(props: { env: EnvironmentView }) {
  return (
    <If when={isUnlinked(props.env)}>
      <Button variant="outline" label={t("remote.forget.menu")} onPress={() => void forget(props.env)} testID={`env-remote-remove-unlinked-${props.env.envId}`} />
    </If>
  );
}
