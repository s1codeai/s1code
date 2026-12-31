import { untracked } from "nsh";
import { t } from "nsh/i18n";
import { isLive, LOCAL, localOnline } from "../../store/session";
import type { EnvironmentView } from "../../store/types";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { currentDaemonInfo, restartingDaemon, restartLocalDaemon } from "../settings/daemon";
import { copyDiagnostics, forget, toggleEnabled, togglePinned } from "./actions";
import { openRenameDialog } from "./RenameDialog";

export function MachineItems(props: { env: EnvironmentView }) {
  const { local, renames, on } = untracked(() => ({
    local: props.env.envId === LOCAL,
    renames: props.env.renameBlocked == null || props.env.renameBlocked === "notConnected",
    on: props.env.enabled,
  }));
  const blocked = () => !isLive() || !localOnline() || restartingDaemon() || Boolean(currentDaemonInfo()?.restartUnavailable);
  return (
    <>
      <MenuItem icon={props.env.pinned ? "unpin" : "pin"} label={props.env.pinned ? t("env.unpin") : t("env.pin")} onSelect={() => togglePinned(props.env)} testID={`env-remote-pin-${props.env.envId}`} />
      <If when={renames}>
        <MenuItem icon="rename" label={t("env.rename.action")} asks disabled={props.env.renameBlocked != null} onSelect={() => openRenameDialog(props.env.envId)} testID={`env-remote-rename-${props.env.envId}`} />
      </If>
      <If when={local} else={
        <>
          <MenuItem icon="copy" label={t("remote.copyDiagnostics")} onSelect={() => copyDiagnostics(props.env)} testID={`env-remote-diagnostics-${props.env.envId}`} />
          <MenuSeparator />
          <If when={on}>
            <MenuItem icon="turn-off" label={t("machines.turnOff")} description={t("machines.turnOffHint")} onSelect={() => toggleEnabled(props.env)} testID={`env-remote-switch-${props.env.envId}`} />
          </If>
          <MenuItem icon="trash" label={t("remote.forget.action")} asks destructive onSelect={() => void forget(props.env)} testID={`env-remote-forget-${props.env.envId}`} />
        </>
      }>
        <MenuItem icon="refresh" label={t("settings.env.restart")} disabled={blocked()} onSelect={restartLocalDaemon} testID="env-restart" />
      </If>
    </>
  );
}
