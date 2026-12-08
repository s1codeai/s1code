import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { copyText, reportAsync } from "../../shared/feedback";
import { LOCAL } from "../../store/session";
import { retryUpdates, updateBusy, updateMachine, updates } from "../../store/updates";
import type { AgentMaintenanceView, UpdateMachineView } from "../../store/types";
import { Button } from "../../ui/Button";
import { DialogNotice } from "../../ui/Dialog";
import { Glyph } from "../../ui/Glyph";
import { Txt } from "../../ui/Txt";
import { SettingGroup } from "../../ui/Setting";
import { openUpdates } from "./dialog";
import { agentStatusText, progressText, skipText, updateFailure, updateMachineName } from "./presentation";

export function FleetUpdateButton(props: { agents?: boolean }) {
  return (
    <If when={props.agents ? updates().hasAgents : updates().hasDaemons}>
      <Button testID={props.agents ? "agents-update-all" : "environments-update-all"} label={t("updates.updateAll")} icon="arrow-down"
        variant="outline" disabled={updateBusy()} onPress={() => openUpdates(props.agents ? "agents" : "daemons")} />
    </If>
  );
}

export function UpdateSubtitle(props: { envId: string; version?: boolean }) {
  const row = () => updateMachine(props.envId);
  return (
    <If when={row()}>
      {(machine) => (
        <View class="min-w-0 gap-0.5">
          <If when={props.version && machine().current}>
            <Txt size="small" tone="3">{t("updates.daemonVersion", { version: machine().current })}</Txt>
          </If>
          <If when={machine().action === "restartBundled"}>
            <Txt size="small" tone="warning">{t("updates.restartBundled", { target: machine().target })}</Txt>
          </If>
          <If when={machine().updateAvailable && machine().action !== "restartBundled"}>
            <Txt size="small" tone="warning" testID={`update-available-${machine().envId}`}>
              {t("updates.available", { current: machine().current, target: machine().target })}
            </Txt>
          </If>
          <If when={machine().updateAvailable && machine().skip && !machine().failure}>
            <Txt size="small" tone="3">{skipText(machine())}</Txt>
          </If>
          <If when={machine().failure}>
            {(failure) => <Txt size="small" tone="destructive">{updateFailure(failure())}</Txt>}
          </If>
        </View>
      )}
    </If>
  );
}

export function MachineUpdateButton(props: { envId: string }) {
  return (
    <If when={updateMachine(props.envId)}>
      {(machine) => (
        <If when={machine().retry} else={
          <If when={machine().action} else={
            <If when={machine().manualCommand}>
              {(command) => <Button variant="outline" icon="copy" label={t("updates.copyCommand")} onPress={() => copyText(command())} testID={`copy-update-${props.envId}`} />}
            </If>
          }>
            <Button variant="outline" icon="arrow-down" label={machine().action === "restartBundled" ? t("updates.restart") : t("updates.confirm")}
              disabled={updateBusy()} onPress={() => openUpdates("machine", props.envId)} testID={`update-machine-${props.envId}`} />
          </If>
        }>
          <Button variant="outline" label={t("updates.retry")} onPress={() => reportAsync(retryUpdates(props.envId))} testID={`retry-update-${props.envId}`} />
        </If>
      )}
    </If>
  );
}

function AgentUpdateRow(props: { machine: UpdateMachineView; agent: AgentMaintenanceView; showMachine?: boolean }) {
  const outputOpen = signal(false);
  const updating = () => props.agent.status === "queued" || props.agent.status === "running";
  const recommended = () => props.agent.latest && t("updates.available", {
    current: props.agent.current ?? "—", target: props.agent.latest,
  });
  const description = () => updating() && props.agent.status
    ? agentStatusText(props.agent.status)
    : recommended() || (props.agent.status ? agentStatusText(props.agent.status) : undefined);
  return (
    <View class="min-w-0 gap-1 py-1" testID={`update-agent-${props.machine.envId}-${props.agent.agentId}`}>
      <View class="flex-row flex-wrap items-start justify-between gap-2">
        <View class="min-w-[135px] flex-1 gap-1">
          <Txt size="small" weight="medium" shrink>{props.showMachine
            ? t("updates.agentMachine", { machine: updateMachineName(props.machine.envId, props.machine.label), name: props.agent.name })
            : props.agent.name}</Txt>
          <If when={description()}>{(description) => <Txt size="small" tone={props.agent.latest ? "warning" : "3"}>{description()}</Txt>}</If>
        </View>
        <If when={props.agent.oneClick} else={
          <If when={updating() ? undefined : props.agent.command}>
            {(command) => <Button variant="outline" icon="copy" label={t("updates.copyCommand")} onPress={() => copyText(command())} />}
          </If>
        }>
          <Button variant="outline" label={props.agent.status === "failed" ? t("updates.retry") : t("updates.confirm")} disabled={updateBusy()}
            onPress={() => openUpdates("agent", props.machine.envId, props.agent.agentId)} testID={`update-agent-start-${props.agent.agentId}`} />
        </If>
      </View>
      <If when={props.agent.failure}>{(failure) => <Txt size="small" tone="destructive">{updateFailure(failure())}</Txt>}</If>
      <If when={updating() ? props.agent.progress : undefined}>{(progress) => <Txt size="small" tone="3" lines={2}>{progress()}</Txt>}</If>
      <If when={props.agent.output}>
        {(output) => (
          <View class="items-start gap-1">
            <Button icon={outputOpen() ? "chevron-down" : "chevron-right"} label={t("updates.output")} onPress={() => outputOpen.set(!outputOpen())} />
            <If when={outputOpen()}><Txt size="code" tone="3" shrink>{output()}</Txt></If>
          </View>
        )}
      </If>
    </View>
  );
}

export function AgentMaintenanceRows(props: { localAgent?: string; grouped?: boolean }) {
  const rows = () => updates().machines.flatMap((machine) => {
    const localAgent = props.localAgent;
    if (localAgent && machine.envId !== LOCAL) return [];
    const candidates = localAgent ? machine.agents.filter((agent) => agent.agentId === localAgent) : machine.agents;
    return candidates.map((agent) => ({ machine, agent }));
  });
  const list = () => (
    <View class="gap-1 px-2 py-2" testID="settings-agent-updates">
      <Each of={rows()} key={({ machine, agent }) => `${machine.envId}/${agent.agentId}`}>{(row) => (
        <AgentUpdateRow machine={row().machine} agent={row().agent} showMachine={!props.localAgent} />
      )}</Each>
    </View>
  );
  return (
    <If when={rows().length > 0}>
      <If when={props.grouped} else={list()}>
        <SettingGroup label={t("updates.group")}>{list()}</SettingGroup>
      </If>
    </If>
  );
}

export function ComposerUpdateStatus(props: { envId: string; testID: string }) {
  const current = () => {
    const machine = updateMachine(props.envId);
    return machine?.progress === "restarting" || machine?.progress === "downloading" || machine?.progress === "failed"
      ? { machine, progress: machine.progress }
      : undefined;
  };
  return (
    <If when={current()}>
      {(row) => (
        <DialogNotice tone={row().progress === "failed" ? "error" : "neutral"} testID={props.testID}>
          <View class="flex-row flex-wrap items-center gap-2">
            <Glyph kind={row().progress === "failed" ? "destructive" : "spin"} />
            <Txt size="small" weight="medium" shrink>{t("updates.composer", {
              machine: updateMachineName(row().machine.envId, row().machine.label), status: progressText(row().progress),
            })}</Txt>
            <If when={row().machine.retry}>
              <Button label={t("updates.retry")} onPress={() => reportAsync(retryUpdates(props.envId))} />
            </If>
          </View>
          <If when={row().machine.failure}>{(failure) => <Txt size="small" tone="destructive">{updateFailure(failure())}</Txt>}</If>
        </DialogNotice>
      )}
    </If>
  );
}
