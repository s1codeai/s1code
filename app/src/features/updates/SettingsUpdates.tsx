import { computed, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { updateBusy, updateMachine, updates } from "../../store/updates";
import type { AgentMaintenanceView, UpdateMachineView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Txt } from "../../ui/Txt";
import { SettingBlock, SettingGroup } from "../../ui/Setting";
import { busyStatus, errorStatus, StatusLine, warningStatus, type Status } from "../../ui/Status";
import { canPreviewUpdates, UpdatePreview } from "./UpdatePreview";
import { updateAction, updateProviders } from "./actions";
import { agentStep, agentStepText, progressText, skipText, updateFailure, updateMachineName } from "./presentation";
import { CopyButton } from "../../shared/CopyButton";

export function FleetUpdateButton() {
  const action = () => updateAction();
  return (
    <If when={updates().hasUpdates || updates().run}>
      <Button testID="environments-update-all" variant="outline" label={action().label} icon={action().icon}
        tooltip={canPreviewUpdates() ? <UpdatePreview /> : undefined} disabled={!action().press} onPress={() => action().press?.()} />
    </If>
  );
}

function updating(agent: AgentMaintenanceView): boolean {
  const step = agentStep(agent.status);
  return step === "waiting" || step === "updating";
}

export const providerUpdateCount = computed(() => updates().machines
  .reduce((count, machine) => count + machine.agents.filter((agent) => agent.latest).length, 0));

export function ProviderUpdateButton() {
  const agents = () => updates().machines.flatMap((machine) => machine.agents);
  return (
    <If when={agents().some((agent) => agent.oneClick || updating(agent))}>
      <Button testID="agents-update-all" label={t("updates.updateAll")} icon="arrow-down" variant="outline"
        disabled={updateBusy() || !agents().some((agent) => agent.oneClick && !updating(agent))} onPress={() => updateProviders()} />
    </If>
  );
}

export function machineUpdateStatus(machine: UpdateMachineView): Status | null {
  if (machine.progress === "ready") return { tone: "neutral", text: progressText("ready") };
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

export function AgentUpdateRow(props: { machine: UpdateMachineView; agent: AgentMaintenanceView; showMachine?: boolean }) {
  const outputOpen = signal(false);
  const step = () => agentStep(props.agent.status);
  const busy = () => updating(props.agent);
  const recommended = () => props.agent.latest && t("updates.available", {
    current: props.agent.current ?? "—", target: props.agent.latest,
  });
  const status = (): Status | null => {
    if (props.agent.failure) return errorStatus(updateFailure(props.agent.failure));
    const current = step();
    if (!current) return null;
    if (current === "failed") return errorStatus(agentStepText(current));
    return busyStatus(props.agent.progress || agentStepText(current));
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
            <StatusLine status={status()} hint={recommended() ?? undefined} />
          </View>
          <If when={props.agent.oneClick} else={
            <If when={busy() ? undefined : props.agent.command}>
              {(command) => <CopyButton variant="outline" label={t("updates.copyCommand")} text={command} />}
            </If>
          }>
            <Button variant="outline" label={props.agent.status === "failed" ? t("updates.retry") : t("updates.confirm")} disabled={updateBusy() || busy()}
              onPress={() => updateProviders(props.machine.envId, props.agent.agentId)} testID={`update-agent-start-${props.machine.envId}-${props.agent.agentId}`} />
          </If>
        </View>
        <If when={step() ? props.agent.output : undefined}>
          {(output) => (
            <View class="items-start gap-1">
              <Button icon="chevron-right" turned={outputOpen()} label={t("updates.output")} onPress={() => outputOpen.set(!outputOpen())} />
              <If when={outputOpen()}><Txt size="code" tone="3" shrink>{output()}</Txt></If>
            </View>
          )}
        </If>
      </View>
    </SettingBlock>
  );
}

const waitingAgents = (machine: UpdateMachineView) => machine.agents.filter((agent) => agent.latest || agentStep(agent.status));

export function agentUpdate(envId: string, agentId: string): AgentMaintenanceView | undefined {
  const machine = updateMachine(envId);
  return machine && waitingAgents(machine).find((agent) => agent.agentId === agentId);
}

export function AgentUpdateButton(props: { envId: string; agent: AgentMaintenanceView; open: () => void }) {
  const failed = () => props.agent.failure ? updateFailure(props.agent.failure) : undefined;
  return (
    <Button variant="outline" label={props.agent.oneClick ? t("updates.confirm") : t("updates.view")} busy={updating(props.agent)} failed={failed()}
      disabled={updating(props.agent) || (props.agent.oneClick && updateBusy())} testID={`agent-update-${props.agent.agentId}`}
      onPress={() => { if (props.agent.oneClick) updateProviders(props.envId, props.agent.agentId); else props.open(); }} />
  );
}

export function AgentMaintenanceRows(props: { envId: string; agentId?: string; children?: JSX.Element }) {
  const machines = () => {
    return updates().machines.filter((machine) => (machine.envId === props.envId) === !!props.agentId);
  };
  const rows = () => machines().flatMap((machine) => {
    const agentId = props.agentId;
    return waitingAgents(machine)
      .filter((agent) => !agentId || agent.agentId === agentId)
      .map((agent) => ({ machine, agent }));
  });
  return (
    <If when={rows().length > 0 || props.children}>
      <SettingGroup label={t("updates.group")} testID="settings-agent-updates-group" trailing={props.agentId ? undefined : <ProviderUpdateButton />}>
        <Each of={rows()} key={({ machine, agent }) => `${machine.envId}/${agent.agentId}`}>{(row) => (
          <AgentUpdateRow machine={row().machine} agent={row().agent} showMachine={!props.agentId} />
        )}</Each>
        {props.children}
      </SettingGroup>
    </If>
  );
}
