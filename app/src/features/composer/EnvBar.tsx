import { View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { environmentOf, LOCAL, type Connection, type EnvironmentView, type OfflineReason, type ThreadView, type Transport } from "../../store/client";
import { EnvIndicator } from "../shell/EnvIndicator";
import { Menu, MenuItem, MenuNote, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { Icon } from "../../ui/Icon";
import { composerInset } from "../../ui/layout";
import { Txt } from "../../ui/Txt";
import { copyText, reveal } from "../shell/feedback";
import { shortPath } from "../shell/names";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";
import { ContextRing } from "./ContextRing";

const transportNames: Record<Transport, () => string> = {
  local: () => t("transport.local"),
};

const offlineTexts: Record<OfflineReason, (env: EnvironmentView) => string> = {
  daemonMissing: () => t("connection.daemonMissing"),
  daemonStartFailed: () => t("connection.daemonStartFailed"),
  daemonStartTimeout: () => t("connection.daemonStartFailed"),
  rejected: (env) => (env.rejection === "protocolMismatch" ? t("connection.protocolMismatch") : t("connection.offline")),
  daemonUnreachable: () => t("connection.offline"),
  disconnected: () => t("connection.offline"),
};

const connectionDetails: Record<Connection, (env: EnvironmentView) => string> = {
  connecting: () => t("connection.connecting"),
  offline: (env) => (env.error ? offlineTexts[env.error](env) : t("connection.offline")),
  online: (env) => transportNames[env.transport](),
};

export function connectionDetail(env: EnvironmentView | undefined): string {
  return env ? connectionDetails[env.connection](env) : t("transport.local");
}

export function gitStatusDetail(git: NonNullable<ThreadView["gitStatus"]>): string {
  const parts = [];
  if (git.ahead > 0) parts.push(t("envbar.gitAhead", { count: git.ahead }));
  if (git.behind > 0) parts.push(t("envbar.gitBehind", { count: git.behind }));
  parts.push(git.dirtyFiles === 0 ? t("envbar.gitClean") : tn("envbar.gitDirty", git.dirtyFiles));
  return parts.join(" · ");
}

function EnvTrigger(props: { envId: string; branch?: string; project?: string; testID: string }) {
  const env = () => environmentOf(props.envId);
  return (
    <MenuTrigger
      variant="inline"
      testID={props.testID}
      leading={
        <View class="shrink-0 pl-[5px]">
          <EnvIndicator envId={props.envId} />
        </View>
      }
      label={props.project}
      trailing={
        <If when={props.branch}>
          {(branch) => (
            <View class="min-w-0 max-w-[260px] shrink flex-row items-center gap-1.5 pl-1">
              <Icon name="branch" size={14} tone="3" />
              <Txt testID="git-status" size="small" tone="3" lines={1} shrink>{branch()}</Txt>
            </View>
          )}
        </If>
      }
      detail={env()?.connection === "online" ? undefined : connectionDetail(env())}
      detailTone="warning"
      detailTestID="connection-detail"
    />
  );
}

export function EnvMenu(props: { envId?: string; git?: ThreadView["gitStatus"]; branch?: string | null; root?: string; project?: string; testID: string; placement?: "top" | "bottom" }) {
  const id = () => props.envId ?? LOCAL;
  const branch = () => props.git ? props.git.branch || t("envbar.detached") : props.branch ?? undefined;
  const statusLine = () => props.git
    ? t("envbar.gitStatus", { branch: branch() ?? "", status: gitStatusDetail(props.git) })
    : branch();
  const env = () => environmentOf(id());
  return (
    <Menu label={t("envbar.runOn")} align="start" placement={props.placement ?? "top"} trigger={<EnvTrigger branch={statusLine()} envId={id()} project={props.project} testID={props.testID} />}>
      <MenuNote text={t("envbar.runOn")} />
      <MenuItem
        checkable
        checked
        leading={<EnvIndicator envId={id()} />}
        label={id() === LOCAL ? t("env.local") : id()}
        description={connectionDetail(env())}
      />
      <If when={props.git}>
        {(git) => (
          <MenuNote text={t("envbar.gitStatus", {
            branch: branch() ?? "",
            status: gitStatusDetail(git()),
          })} />
        )}
      </If>
      <If when={props.root}>
        {(root) => (
          <>
            <MenuSeparator />
            <MenuNote text={shortPath(root())} />
            <MenuItem icon="external" label={t("settings.workspace.reveal")} onSelect={() => reveal(root())} />
            <MenuItem icon="copy" label={t("workspace.copyPath")} onSelect={() => copyText(root())} />
          </>
        )}
      </If>
    </Menu>
  );
}

export function EnvBar(props: { root?: string; project?: string }) {
  const scope = ThreadScopeContext();
  const subagent = () => {
    const thread = scope.thread();
    return thread?.parentThreadId != null && thread.creationSource !== "sideChat";
  };
  return (
    <View testID={scopedTestId(scope, "status-line")} class="h-6 flex-row items-center gap-2" style={{ paddingHorizontal: composerInset }}>
      <If when={!subagent()}>
        <EnvMenu
          envId={scope.thread()?.envId}
          git={scope.thread()?.gitStatus}
          branch={scope.thread()?.branch}
          root={props.root}
          project={props.project}
          testID={scopedTestId(scope, "env-menu")}
        />
      </If>
      <View class="flex-1" />
      <ContextRing />
    </View>
  );
}
