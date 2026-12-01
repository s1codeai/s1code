import { View } from "nsh";
import { t } from "nsh/i18n";
import { localEnvironment, revealPath, type EnvironmentView } from "../../store/client";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { Menu, MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { shortPath } from "../settings/common";
import { copyText } from "../sidebar/actions";
import { environmentName } from "../sidebar/Sidebar";
import { ContextRing } from "./ContextRing";

function transportName(transport: string | undefined): string {
  switch (transport) {
    case "tailscale":
      return t("transport.tailscale");
    case "relay":
      return t("transport.relay");
    default:
      return t("transport.local");
  }
}

function offlineReason(code: string | null | undefined): string {
  switch (code) {
    case "daemon_missing":
      return t("connection.daemonMissing");
    case "daemon_start_failed":
    case "daemon_start_timeout":
      return t("connection.daemonStartFailed");
    case "protocol_mismatch":
      return t("connection.protocolMismatch");
    default:
      return t("connection.offline");
  }
}

export function connectionDetail(env: EnvironmentView | undefined): string {
  if (env?.connection === "connecting") return t("connection.connecting");
  if (env?.connection === "offline") return offlineReason(env.error);
  return transportName(env?.transport);
}

function connectionGlyph(env: EnvironmentView | undefined): "success" | "warning" | "spin" {
  switch (env?.connection) {
    case "online":
      return "success";
    case "offline":
      return "warning";
    default:
      return "spin";
  }
}

function EnvTrigger(props: { root?: string; project?: string; testID: string }) {
  const env = () => localEnvironment();
  const online = () => env()?.connection === "online";
  return (
    <View
      testID={props.testID}
      class="group -mx-1.5 h-6 min-w-0 shrink flex-row items-center gap-1.5 rounded-md px-1.5 transition-colors duration-100 hover:bg-surface-2 aria-expanded:bg-surface-3"
    >
      <If when={online()} else={<Glyph kind={connectionGlyph(env())} testID="connection-glyph" />}>
        <Icon name="laptop" size={14} tone="2" />
      </If>
      <Txt tone="2" lines={1} shrink>
        {props.project ? t("envbar.location", { env: environmentName(env()), project: props.project }) : environmentName(env())}
      </Txt>
      <If when={!online()}>
        <Txt size="small" tone="warning" lines={1} testID="connection-detail">
          {connectionDetail(env())}
        </Txt>
      </If>
      <Icon name="chevron-down" size={12} tone="3" />
    </View>
  );
}

export function EnvMenu(props: { root?: string; project?: string; testID: string; placement?: "top" | "bottom" }) {
  const env = () => localEnvironment();
  return (
    <Menu label={t("envbar.runOn")} align="start" placement={props.placement ?? "top"} trigger={<EnvTrigger root={props.root} project={props.project} testID={props.testID} />}>
      <MenuNote text={t("envbar.runOn")} />
      <MenuItem
        checkable
        checked
        leading={<Icon name="laptop" size={14} tone="2" />}
        label={environmentName(env())}
        description={connectionDetail(env())}
      />
      <If when={props.root}>
        {(root) => (
          <>
            <MenuSeparator />
            <MenuNote text={shortPath(root())} />
            <MenuItem icon="external" label={t("settings.workspace.reveal")} onSelect={() => revealPath(root())} />
            <MenuItem icon="copy" label={t("workspace.copyPath")} onSelect={() => copyText(root())} />
          </>
        )}
      </If>
    </Menu>
  );
}

export function EnvBar(props: { root?: string; project?: string }) {
  return (
    <View testID="status-line" class="h-6 flex-row items-center gap-2 px-[9px]">
      <EnvMenu root={props.root} project={props.project} testID="env-menu" />
      <View class="flex-1" />
      <ContextRing />
    </View>
  );
}
