import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { layoutNext } from "../../ui/motion";
import { reportAsync } from "../../shared/feedback";
import { retryUpdates, updateBusy, updateMachine, updates } from "../../store/updates";
import type { AgentMaintenanceView, UpdateMachineView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Notice, NoticeSlot } from "../../ui/Notice";
import { Txt } from "../../ui/Txt";
import { SettingBlock, SettingGroup } from "../../ui/Setting";
import { busyStatus, errorStatus, StatusLine, warningStatus, type Status } from "../../ui/Status";
import { requestUpdates } from "./dialog";
import { agentStatusText, machineActionLabel, progressText, skipText, updateFailure, updateMachineName } from "./presentation";
import { CopyButton } from "../../shared/CopyButton";

export function FleetUpdateButton(props: { providerEnv?: string }) {
  const available = () => props.providerEnv
    ? updateMachine(props.providerEnv)?.agents.some((agent) => agent.oneClick)
    : updates().hasDaemons;
  return (
    <If when={available()}>
      <Button testID={props.providerEnv ? "agents-update-all" : "environments-update-all"}
        label={props.providerEnv ? t("updates.updateAll") : machineActionLabel(updates().machines)} icon="arrow-down"
        variant="outline" disabled={updateBusy()} onPress={() => requestUpdates(props.providerEnv ? "agents" : "daemons", props.providerEnv)} />
    </If>
  );
}

export function machineUpdateStatus(machine: UpdateMachineView): Status | null {
  if (machine.progress === "downloading") return { ...busyStatus(progressText(machine.progress)), percent: machine.percent };
  if (machine.progress === "restarting" || machine.progress === "waiting") return busyStatus(progressText(machine.progress));
  if (machine.failure) return errorStatus(updateFailure(machine.failure), { testID: `update-failure-${machine.envId}` });
  if (machine.action === "restartBundled") return warningStatus(t("updates.restartBundled", { target: machine.target ?? "—" }));
  if (!machine.updateAvailable) return null;
  const available = t("updates.available", { current: machine.current ?? "—", target: machine.target ?? "—" });
  return warningStatus(machine.skip ? `${available} · ${skipText(machine)}` : available, { testID: `update-available-${machine.envId}` });
}

export function UpdateSubtitle(props: { envId: string; version?: boolean }) {
  const machine = () => updateMachine(props.envId);
  const status = () => {
    const current = machine();
    return current ? machineUpdateStatus(current) : null;
  };
  const hint = () => {
    const current = props.version ? machine()?.current : undefined;
    return current ? t("updates.daemonVersion", { version: current }) : undefined;
  };
  return (
    <If when={status() || hint()}>
      <View class="min-w-0 shrink flex-row items-center gap-1">
        <Txt size="small" tone="4">{t("list.dot")}</Txt>
        <StatusLine status={status()} hint={hint()} />
      </View>
    </If>
  );
}

function retryMachine(machine: UpdateMachineView) {
  if (machine.action === "updateDesktop") requestUpdates("machine", machine.envId);
  else reportAsync(retryUpdates(machine.envId));
}

function machineButtonLabel(machine: UpdateMachineView) {
  if (machine.action === "restartBundled") return t("updates.restart");
  return machine.action === "updateDesktop" ? t("updates.updateApp") : t("updates.confirm");
}

export function MachineUpdateButton(props: { envId: string }) {
  return (
    <If when={updateMachine(props.envId)}>
      {(machine) => (
        <If when={machine().retry} else={
          <If when={machine().action}>
            <Button variant="outline" icon="arrow-down" label={machineButtonLabel(machine())}
              disabled={updateBusy()} onPress={() => requestUpdates("machine", props.envId)} testID={`update-machine-${props.envId}`} />
          </If>
        }>
          <Button variant="outline" label={t("updates.retry")} onPress={() => retryMachine(machine())} testID={`retry-update-${props.envId}`} />
        </If>
      )}
    </If>
  );
}

export function AgentUpdateRow(props: { machine: UpdateMachineView; agent: AgentMaintenanceView; showMachine?: boolean }) {
  const outputOpen = signal(false);
  const updating = () => props.agent.status === "queued" || props.agent.status === "running";
  const recommended = () => props.agent.latest && t("updates.available", {
    current: props.agent.current ?? "—", target: props.agent.latest,
  });
  const hint = () => recommended() || (props.agent.status ? agentStatusText(props.agent.status) : undefined);
  const status = (): Status | null => {
    if (props.agent.failure) return errorStatus(updateFailure(props.agent.failure));
    if (!updating()) return null;
    return busyStatus(props.agent.progress || (props.agent.status ? agentStatusText(props.agent.status) : t("updates.progress.agents")));
  };
  return (
    <SettingBlock testID={`update-agent-${props.machine.envId}-${props.agent.agentId}`}>
      <View class="min-w-0 gap-1">
        <View class="flex-row flex-wrap items-center justify-between gap-2">
          <View class="min-w-[135px] flex-1 gap-0.5">
            <If when={props.showMachine}>
              <Txt size="small" weight="medium" lines={1} shrink>{t("updates.agentMachine", {
                machine: updateMachineName(props.machine.envId, props.machine.label), name: props.agent.name,
              })}</Txt>
            </If>
            <StatusLine status={status()} hint={hint()} />
          </View>
          <If when={props.agent.oneClick} else={
            <If when={updating() ? undefined : props.agent.command}>
              {(command) => <CopyButton variant="outline" label={t("updates.copyCommand")} text={command} />}
            </If>
          }>
            <Button variant="outline" label={props.agent.status === "failed" ? t("updates.retry") : t("updates.confirm")} disabled={updateBusy()}
              onPress={() => requestUpdates("agent", props.machine.envId, props.agent.agentId)} testID={`update-agent-start-${props.agent.agentId}`} />
          </If>
        </View>
        <If when={props.agent.output}>
          {(output) => (
            <View class="items-start gap-1">
              <Button icon="chevron-right" turned={outputOpen()} label={t("updates.output")} onPress={() => { layoutNext(); outputOpen.set(!outputOpen()); }} />
              <If when={outputOpen()}><Txt size="code" tone="3" shrink>{output()}</Txt></If>
            </View>
          )}
        </If>
      </View>
    </SettingBlock>
  );
}

export function AgentMaintenanceRows(props: { envId: string; agentId?: string }) {
  const rows = () => updates().machines.flatMap((machine) => {
    if (machine.envId !== props.envId) return [];
    const agentId = props.agentId;
    const candidates = agentId ? machine.agents.filter((agent) => agent.agentId === agentId) : machine.agents;
    return candidates.map((agent) => ({ machine, agent }));
  });
  return (
    <If when={rows().length > 0}>
      <SettingGroup label={t("updates.group")} testID="settings-agent-updates-group">
        <Each of={rows()} key={({ machine, agent }) => `${machine.envId}/${agent.agentId}`}>{(row) => (
          <AgentUpdateRow machine={row().machine} agent={row().agent} showMachine={!props.agentId} />
        )}</Each>
      </SettingGroup>
    </If>
  );
}

const failureText = (failure: Parameters<typeof updateFailure>[0] | null | undefined) => (failure ? updateFailure(failure) : undefined);

export function ComposerUpdateStatus(props: { envId?: string; identity?: unknown; testID: string }) {
  const current = () => {
    const machine = props.envId ? updateMachine(props.envId) : undefined;
    return machine?.progress === "restarting" || machine?.progress === "downloading" || machine?.progress === "failed"
      ? { machine, progress: machine.progress }
      : undefined;
  };
  return (
    <NoticeSlot when={current()} identity={props.identity}>
      {(row) => (
        <Notice
          glyph={row().progress === "failed" ? "destructive" : "spin"}
          title={t("updates.composer", {
            machine: updateMachineName(row().machine.envId, row().machine.label), status: progressText(row().progress),
          })}
          detail={failureText(row().machine.failure)}
          testID={props.testID}
          actions={row().machine.retry && props.envId ? (
            <Button label={t("updates.retry")} onPress={() => retryMachine(row().machine)} />
          ) : undefined}
        />
      )}
    </NoticeSlot>
  );
}
