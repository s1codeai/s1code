import { showWorktreeSettingsFirst } from "../../../shared/dialogs";
import { isRenaming, startRename } from "../../../shared/rename";
import { View } from "nsh";
import { t } from "nsh/i18n";
import { Row, SelectRow, settingText, SwitchRow, Target } from "../rows";
import { agentOf, agentsIn, environmentOf, LOCAL, projectGroups, projectKey, settings, settingsIn, workspaces, isLive } from "../../../store/session";
import { saveWorktreeLaunch, saveWorktreesDirectory, updateSettings } from "../../../store/settings";
import { setProjectAgent, setProjectSparsePatterns } from "../../../store/threads";
import type { FailureCode, ProjectView, WorktreeSubmodules } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../../ui/Menu";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { openAddProject } from "../../newthread/actions";
import { persist, reveal } from "../../../shared/feedback";
import { failureText } from "../../../shared/failures";
import { environmentName, shortPath } from "../../../shared/names";
import { InlineInput } from "../../../ui/InlineInput";
import { finishWorkspaceRename, removeWorkspace } from "../../sidebar/actions";
import { WorktreeManagement, worktreeRows } from "./WorktreeManagement";
import { BranchNaming, branchNamingEntry } from "./BranchNaming";
import { openRepositorySettings, openSetting, targetRow } from "../navigation";
import { SettingDisclosure } from "../SettingDisclosure";

const addWorkspace = settingText("settings.workspace.add");
const workspaceEntry = (project: ProjectView) => settingText("settings.workspace.agent", {
  scope: project.projectId,
  context: project.name,
  aliases: ["settings.workspace.rename", "settings.workspace.reveal", "settings.workspace.remove"],
  keywords: [project.name],
});
const sparsePatternsEntry = (project: ProjectView) => settingText("settings.workspace.sparsePatterns", {
  scope: project.projectId,
  context: project.name,
  keywords: [project.name, "Git", "sparse checkout"],
});

const location = settingText("settings.worktree.location", { aliases: ["settings.worktree.resetLocation"] });
const startFromOrigin = settingText("new.worktree.startFromOrigin", { aliases: ["settings.worktree.startFromRemoteDefault"] });
const cloneBase = settingText("clone.baseDirectory");
const cloneLayout = settingText("clone.hostFolders");
export const submodulesEntry = settingText("settings.worktree.submodules", { keywords: ["git", "submodule", "recursive", "top-level"] });
const submoduleWireValues: Record<WorktreeSubmodules, string> = {
  recursive: "recursive", topLevel: "top-level", none: "none",
};

export const workspacesRows = () => [branchNamingEntry, addWorkspace, ...workspaces().flatMap((project) => [workspaceEntry(project), sparsePatternsEntry(project)]), cloneBase, cloneLayout, location, startFromOrigin, submodulesEntry, ...worktreeRows()];

function WorkspaceRow(props: { project: ProjectView; showMachine: boolean }) {
  const fallbackAgent = () => agentOf(settingsIn(props.project.envId).defaultAgentId, props.project.envId)?.name ?? "";
  return (
    <Row
      entry={workspaceEntry(props.project)}
      title={props.project.name}
      description={props.showMachine || props.project.envId !== LOCAL
        ? t("settings.workspace.onEnvironment", { env: environmentName(environmentOf(props.project.envId), props.project.envId), path: props.project.workspaceRoot })
        : shortPath(props.project.workspaceRoot)}
      editor={
        isRenaming(projectKey(props.project), "settings") ? (
          <InlineInput
            testID={`workspace-${props.project.projectId}-rename`}
            value={props.project.name}
            label={t("settings.workspace.rename")}
            onDone={(value) => finishWorkspaceRename(props.project, value)}
          />
        ) : undefined
      }
      testID={`workspace-${props.project.projectId}`}
      leading={<Icon name="folder" size={16} tone="3" />}
    >
      <Select
        testID={`workspace-${props.project.projectId}-agent`}
        label={t("settings.workspace.agent")}
        value={props.project.defaultAgentId ?? ""}
        disabled={!isLive()}
        options={[
          { value: "", label: fallbackAgent() ? t("settings.workspace.agentDefaultNamed", { agent: fallbackAgent() }) : t("settings.workspace.agentDefault") },
          ...agentsIn(props.project.envId)
            .filter((agent) => agent.enabled)
            .map((agent) => ({ value: agent.agentId, label: agent.name })),
        ]}
        onChange={(value) => persist(setProjectAgent(props.project, value))}
      />
      <Menu
        label={t("settings.workspace.more")}
        align="end"
        width="narrow"
        trigger={<MenuIconTrigger icon="more" size={26} iconSize={16} testID={`workspace-${props.project.projectId}-more`} />}
        testID={`workspace-${props.project.projectId}-more`}
      >
        <MenuItem label={t("settings.workspace.rename")} disabled={!isLive()} onSelect={() => startRename(projectKey(props.project), "settings")} />
        <If when={props.project.envId === LOCAL}>
          <MenuItem label={t("settings.workspace.reveal")} onSelect={() => reveal(props.project.workspaceRoot)} />
          <MenuItem label={t("settings.repository.title")} onSelect={() => openRepositorySettings(props.project.projectId)} />
          <MenuItem label={sparsePatternsEntry(props.project).label()} testID="workspace-menu-sparse-patterns"
            onSelect={() => openSetting("workspaces", sparsePatternsEntry(props.project).id)} />
        </If>
        <MenuSeparator />
        <MenuItem
          label={t("settings.workspace.remove")}
          disabled={!isLive()}
          onSelect={() => void removeWorkspace(props.project)}
          testID={`workspace-${props.project.projectId}-remove`}
        />
      </Menu>
    </Row>
  );
}

function SparsePatternsRow(props: { project: ProjectView }) {
  const entry = () => sparsePatternsEntry(props.project);
  const save = (path: string | null) => setProjectSparsePatterns(props.project, path);
  return (
    <Row entry={entry()} description={t("settings.workspace.sparsePatternsHint")}
      reset={{ visible: !!props.project.worktreeSparsePatternsPath, disabled: !isLive(), save: () => save(null) }}>
      <TextField testID="setting-worktree-sparse-patterns" label={entry().label()}
        value={props.project.worktreeSparsePatternsPath ?? ""} placeholder={t("settings.workspace.sparsePatternsPlaceholder")}
        mono width="small" disabled={!isLive()} onCommit={(value) => persist(save(value.trim() || null))} />
    </Row>
  );
}

function WorktreeLocation() {
  const locationFailure = (code: FailureCode | null | undefined) =>
    code === "invalidParams" ? t("settings.worktree.invalidLocation") : failureText(code);
  const commit = (value: string) => {
    if (isLive()) persist(saveWorktreesDirectory(value), locationFailure);
  };
  const reset = () => {
    if (isLive()) persist(saveWorktreesDirectory(""), locationFailure);
  };
  return (
    <SettingGroup label={t("settings.worktree.creation")}>
      <Row entry={location} description={t("settings.worktree.locationHint")}>
        <TextField
          testID="worktrees-location"
          label={t("settings.worktree.location")}
          placeholder={t("settings.worktree.defaultLocation")}
          value={settings().worktreesDirectory}
          width="small"
          mono
          disabled={!isLive()}
          onCommit={commit}
        />
        <If when={settings().worktreesDirectory !== ""}>
          <Button
            label={t("settings.worktree.reset")}
            accessibilityLabel={t("settings.worktree.resetLocation")}
            testID="worktrees-location-reset"
            disabled={!isLive()}
            onPress={reset}
          />
        </If>
      </Row>
      <SwitchRow
        entry={startFromOrigin}
        label={t("settings.worktree.startFromRemoteDefault")}
        description={t("settings.worktree.startFromRemoteHint")}
        testID="setting-worktrees-start-from-origin"
        checked={settings().newWorktreesStartFromOrigin}
        disabled={!isLive()}
        save={(checked) => saveWorktreeLaunch({ startFromOrigin: checked })}
      />
      <SettingDisclosure title={t("settings.provider.advanced")} testID="settings-worktree-advanced" reveal={targetRow() === submodulesEntry.id}>
        <SelectRow<WorktreeSubmodules>
          entry={submodulesEntry}
          description={t("settings.worktree.submodulesHint")}
          testID="setting-worktree-submodules"
          value={settings().worktreeSubmodules}
          disabled={!isLive()}
          options={[
            { value: "recursive", label: t("settings.worktree.submodulesRecursive") },
            { value: "topLevel", label: t("settings.worktree.submodulesTopLevel") },
            { value: "none", label: t("settings.worktree.submodulesSkip") },
          ]}
          save={(mode) => updateSettings({ worktree_submodules: submoduleWireValues[mode] })}
        />
      </SettingDisclosure>
    </SettingGroup>
  );
}

function CloneLocation() {
  return (
    <SettingGroup label={t("clone.group")}>
      <Row entry={cloneBase} description={t("clone.baseDirectoryHint")}>
        <TextField testID="setting-clone-base" label={cloneBase.label()} placeholder={t("clone.basePlaceholder")}
          width="small" mono value={settings().addProjectBaseDirectory} disabled={!isLive()}
          onCommit={(directory) => persist(updateSettings({ add_project_base_directory: directory }))} />
      </Row>
      <SwitchRow entry={cloneLayout} testID="setting-clone-host-folders" description={t("clone.hostFoldersHint")}
        checked={settings().ghqCloneLayout} disabled={!isLive()}
        save={(enabled) => updateSettings({ ghq_clone_layout: enabled })} />
    </SettingGroup>
  );
}

export function WorkspacesPage() {
  return (
    <View testID="settings-page-workspaces">
      <SettingsHeader
        title={t("settings.page.workspaces")}
        description={t("settings.workspacesHint")}
        trailing={
          <Target entry={addWorkspace}>
            <Button variant="outline" icon="plus" label={addWorkspace.label()} disabled={!isLive()} onPress={openAddProject} testID="workspace-add" />
          </Target>
        }
      />
      <If when={showWorktreeSettingsFirst()}><WorktreeManagement /></If>
      <SettingGroup>
        <If when={workspaces().length > 0} else={<SettingRow title={t("settings.workspace.none")} description={t("settings.workspace.noneHint")} />}>
          <Each of={projectGroups()} key={(group) => group.key}>
            {(group) => (
              <>
                <If when={group().members.length > 1}>
                  <View class="px-3 py-2"><Txt size="small" tone="3">{group().name}</Txt></View>
                </If>
                <Each of={group().members} key={projectKey}>
                  {(project) => (
                    <>
                      <WorkspaceRow project={project()} showMachine={group().targets.length > 1} />
                      <If when={project().envId === LOCAL && targetRow() === sparsePatternsEntry(project()).id}>
                        <SparsePatternsRow project={project()} />
                      </If>
                    </>
                  )}
                </Each>
              </>
            )}
          </Each>
        </If>
      </SettingGroup>
      <CloneLocation />
      <WorktreeLocation />
      <BranchNaming />
      <If when={!showWorktreeSettingsFirst()}><WorktreeManagement /></If>
    </View>
  );
}
