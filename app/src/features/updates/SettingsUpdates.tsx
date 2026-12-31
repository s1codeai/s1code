import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { CopyButton } from "../../shared/CopyButton";
import { agentOf } from "../../store/session";
import type { AgentMaintenanceView, UpdateMachineView } from "../../store/types";
import { updateBusy, updateMachine, updates } from "../../store/updates";
import { AgentLogo } from "../../ui/AgentLogo";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { SettingGroup, SettingRow } from "../../ui/Setting";
import { busyStatus, errorStatus, StatusLine, warningStatus, type Status } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { updateProviders } from "./actions";
import { UpdateButton } from "./UpdatePanel";
import { agentStep, agentStepText, localFirst, progressText, skipText, updateFailure, updateMachineName } from "./presentation";

export function FleetUpdateButton() {
  return <If when={updates().hasUpdates || updates().run}><UpdateButton testID="environments-update-all" /></If>;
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
        disabled={updateBusy() || !agents().some((agent) => agent.oneClick && !updating(agent))} onPress={() => void updateProviders()} />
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

export function UpdateSubtitle(props: { envId: string; version?: boolean; stacked?: boolean }) {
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
        <If when={!props.stacked}><Txt size="small" tone="4">{t("list.dot")}</Txt></If>
        <StatusLine status={status()} hint={hint()} />
      </View>
    </If>
  );
}

export function AgentUpdateRow(props: { machine: UpdateMachineView; agent: AgentMaintenanceView; everywhere?: boolean }) {
  const outputOpen = signal(false);
  const step = () => agentStep(props.agent.status);
  const busy = () => updating(props.agent);
  const id = () => `${props.machine.envId}-${props.agent.agentId}`;
  const output = () => step() ? props.agent.output ?? undefined : undefined;
  const title = () => props.everywhere && updates().machines.length > 1
    ? t("updates.agentMachine", { name: props.agent.name, machine: updateMachineName(props.machine.envId, props.machine.label) })
    : props.agent.name;
  const status = (): Status | null => {
    if (props.agent.failure) return errorStatus(updateFailure(props.agent.failure));
    const current = step();
    if (!current) return null;
    return current === "failed" ? errorStatus(agentStepText(current)) : busyStatus(props.agent.progress || agentStepText(current));
  };
  return (
    <SettingRow
      testID={`update-agent-${id()}`}
      title={title()}
      leading={props.everywhere ? <AgentLogo kind={agentOf(props.agent.agentId, props.machine.envId)?.kind ?? ""} size={18} /> : undefined}
      status={status()}
      description={props.agent.latest ? t("updates.versions", { current: props.agent.current ?? "—", target: props.agent.latest }) : undefined}
      body={outputOpen() && output() ? <Txt size="code" tone="3" shrink>{output() ?? ""}</Txt> : undefined}
    >
      <If when={output()}>
        <IconButton icon="terminal" label={t("updates.output")} selected={outputOpen()} testID={`update-agent-output-${id()}`}
          onPress={() => outputOpen.set(!outputOpen())} />
      </If>
      <If when={props.agent.oneClick || busy()} else={
        <If when={props.agent.command}>
          {(command) => <CopyButton variant="outline" label={t("updates.copyCommand")} text={command} />}
        </If>
      }>
        <Button variant="outline" label={props.agent.status === "failed" ? t("updates.retry") : t("updates.confirm")} labels={[t("updates.retry"), t("updates.confirm")]} disabled={updateBusy() || busy()}
          onPress={() => void updateProviders(props.machine.envId, props.agent.agentId)} testID={`update-agent-start-${id()}`} />
      </If>
    </SettingRow>
  );
}

export function AgentUpdates(props: { only?: { envId: string; agentId: string } }) {
  const everywhere = computed(() => !props.only);
  const rows = computed(() => localFirst(updates().machines)
    .filter((machine) => !props.only || machine.envId === props.only.envId)
    .flatMap((machine) => machine.agents
      .filter((agent) => (agent.latest || agentStep(agent.status)) && (!props.only || agent.agentId === props.only.agentId))
      .map((agent) => ({ machine, agent }))));
  return (
    <If when={rows().length > 0}>
      <SettingGroup label={t("updates.group")} testID="settings-agent-updates-group" trailing={everywhere() ? <ProviderUpdateButton /> : undefined}>
        <Each of={rows()} key={({ machine, agent }) => `${machine.envId}/${agent.agentId}`}>
          {(row) => <AgentUpdateRow machine={row().machine} agent={row().agent} everywhere={everywhere()} />}
        </Each>
      </SettingGroup>
    </If>
  );
}
