import { untracked } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../i18n/locale";
import { setDrawerOpen, setSettingsOpen } from "../../shared/dialogs";
import { copyText, reportAsync, reveal } from "../../shared/feedback";
import { startRename, type RenamePlace } from "../../shared/rename";
import { agentOf, agentsIn, hasPermission, isOnline, LOCAL, projectKey, settingsIn, source } from "../../store/session";
import { saveProjectAutoPull } from "../../store/settings";
import { setProjectAgent } from "../../store/threads";
import type { ProjectView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { ChoiceItem, MenuItem, MenuSeparator, SubMenu } from "../../ui/Menu";
import { openProjectSettings } from "../settings/navigation";
import { canCreateIn, openNewWorkstream } from "../workstream/actions";
import { newChat, removeWorkspace } from "./actions";

type ItemProps = { project: ProjectView };

const states = [true, false] as const;
const stateLabel = (enabled: boolean) => enabled ? t("settings.autoPullOn") : t("settings.autoPullOff");

function AutoPullMenu(props: ItemProps) {
  const machine = () => settingsIn(props.project.envId);
  const override = () => machine().projectAutoPullOverrides.find(({ projectId }) => projectId === props.project.projectId)?.enabled;
  const value = () => {
    const own = override();
    return own === undefined ? t("picker.default") : stateLabel(own);
  };
  const save = (enabled: boolean | null) => reportAsync(saveProjectAutoPull(props.project.projectId, enabled, props.project.envId));
  return (
    <SubMenu icon="pull" label={t("settings.autoPull")} value={value()} values={[t("picker.default"), ...states.map(stateLabel)]} testID="workspace-menu-auto-pull">
      <ChoiceItem checked={override() === undefined} label={t("settings.workspace.followsDefault", { value: stateLabel(machine().defaultAutoPull) })}
        disabled={!isOnline(props.project.envId)} onSelect={() => void save(null)} testID="workspace-auto-pull-default" />
      <Each of={[...states]}>
        {(state) => <ChoiceItem checked={override() === state()} label={stateLabel(state())}
          disabled={!isOnline(props.project.envId)} onSelect={() => void save(state())} testID={`workspace-auto-pull-${state() ? "on" : "off"}`} />}
      </Each>
    </SubMenu>
  );
}

function AgentMenu(props: ItemProps) {
  const machineDefault = () => agentOf(settingsIn(props.project.envId).defaultAgentId, props.project.envId);
  const agents = () => agentsIn(props.project.envId).filter((agent) => agent.enabled);
  const own = () => agentOf(props.project.defaultAgentId, props.project.envId)?.name;
  const online = () => isOnline(props.project.envId);
  return (
    <SubMenu icon="agent" label={t("settings.workspace.agent")} value={own() ?? t("picker.default")}
      values={[t("picker.default"), ...agents().map((agent) => agent.name)]} testID="workspace-menu-agent">
      <ChoiceItem checked={!props.project.defaultAgentId} disabled={!online()} testID="workspace-agent-default"
        label={machineDefault() ? t("settings.workspace.followsDefault", { value: machineDefault()?.name ?? "" }) : t("picker.default")}
        leading={<If when={machineDefault()}>{(agent) => <AgentLogo kind={agent().kind} size={16} />}</If>}
        onSelect={() => reportAsync(setProjectAgent(props.project, ""))} />
      <Each of={agents()} key={(agent) => agent.agentId}>
        {(agent) => (
          <ChoiceItem checked={props.project.defaultAgentId === agent().agentId} label={agent().name} disabled={!online()}
            leading={<AgentLogo kind={agent().kind} size={16} />} testID={`workspace-agent-${agent().agentId}`}
            onSelect={() => reportAsync(setProjectAgent(props.project, agent().agentId))} />
        )}
      </Each>
    </SubMenu>
  );
}

export function NewItems(props: ItemProps) {
  const projects = untracked(() => canCreateIn(props.project.envId));
  return (
    <>
      <MenuItem icon="new-chat" label={t("nav.newChat")} disabled={source() === "pending" || !hasPermission(props.project.envId, "operate")}
        onSelect={() => newChat(props.project)} testID="workspace-menu-new" />
      <If when={projects}>
        <MenuItem icon="project" label={t("workstream.new")} disabled={!isOnline(props.project.envId)} testID="workspace-menu-new-project"
          onSelect={() => {
            setDrawerOpen(false);
            setSettingsOpen(false);
            openNewWorkstream({ envId: props.project.envId, projectId: props.project.projectId });
          }} />
      </If>
    </>
  );
}

export function WorkspaceMenu(props: ItemProps & { renameIn: Extract<RenamePlace, "row" | "settings"> }) {
  const online = () => isOnline(props.project.envId);
  const settings = () => openProjectSettings(props.project.envId, props.project.projectId);
  return (
    <>
      <NewItems project={props.project} />
      <MenuSeparator />
      <MenuItem icon="rename" label={t("settings.workspace.rename")} disabled={!online()} testID="workspace-menu-rename" onSelect={() => {
        if (props.renameIn === "settings") settings();
        startRename(projectKey(props.project), props.renameIn);
      }} />
      <AgentMenu project={props.project} />
      <AutoPullMenu project={props.project} />
      <MenuItem icon="settings" label={t("settings.project.settings")} onSelect={settings} testID="workspace-menu-settings" />
      <If when={props.project.envId === LOCAL}>
        <MenuItem icon="folder-open" label={desktopText("files.revealInFinder")} onSelect={() => reveal(props.project.workspaceRoot)} testID="workspace-menu-reveal" />
      </If>
      <MenuItem icon="copy" label={t("workspace.copyPath")} onSelect={() => copyText(props.project.workspaceRoot, "path")} testID="workspace-menu-copy" />
      <MenuSeparator />
      <MenuItem icon="trash" destructive label={t("settings.workspace.remove")} asks disabled={!online()}
        onSelect={() => void removeWorkspace(props.project)} testID="workspace-menu-remove" />
    </>
  );
}
