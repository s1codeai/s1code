import { showWorktreeSettingsFirst } from "../../../shared/dialogs";
import { isRenaming, startRename } from "../../../shared/rename";
import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../../i18n/locale";
import { Row, SelectRow, settingText, SwitchRow, Target } from "../rows";
import { agentOf, agentsIn, environmentOf, hasPermission, LOCAL, projectKey, settingsIn } from "../../../store/session";
import { saveWorktreesDirectory, updateSettingsIn } from "../../../store/settings";
import { setProjectAgent, setProjectSparsePatterns, setProjectTrackedFolders } from "../../../store/threads";
import type { FailureCode, ProjectView, TrackedFolderView, WorktreeSubmodules } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../../ui/Menu";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { VirtualRows } from "../../../ui/VirtualRows";
import { TextField } from "../../../ui/TextField";
import { addProjectIn } from "../../newthread/actions";
import { FolderChooserDialog, trackFolder, TrackedFolderLine, type FolderChoice } from "../../newthread/FolderChooser";
import { folderOf } from "../../newthread/projectQuery";
import { persist, reveal } from "../../../shared/feedback";
import { failureSlot } from "../../../ui/failure";
import { errorStatus } from "../../../ui/Status";
import { failureText } from "../../../shared/failures";
import { environmentName, shortPath } from "../../../shared/names";
import { InlineInput } from "../../../ui/InlineInput";
import { finishWorkspaceRename, removeWorkspace } from "../../sidebar/actions";
import { WorktreeManagement, worktreeRows } from "./WorktreeManagement";
import { BranchNaming, branchNamingEntry } from "./BranchNaming";
import { openRepositorySettings, openSetting, targetRow } from "../navigation";
import { scopedSettings, setProjectSettingsTarget, settingsWritable, settingsProject, settingsProjectId, settingsProjects, settingsTarget } from "../../environments/target";
import { StartFromOriginRow, startFromOriginEntry } from "./Chat";
import { SettingsScope } from "../SettingsScope";
import { SettingDisclosure } from "../SettingDisclosure";

const addWorkspace = settingText("settings.workspace.add");
const workspaceEntry = (project: ProjectView) => settingText("settings.workspace.agent", {
  scope: projectKey(project),
  projectScoped: true,
  open: () => setProjectSettingsTarget(project.envId, project.projectId),
  context: project.name,
  aliases: [
    "settings.workspace.rename",
    (locale) => desktopText("settings.workspace.reveal", locale),
    "settings.workspace.remove",
  ],
  keywords: [project.name],
});
const sparsePatternsEntry = (project: ProjectView) => settingText("settings.workspace.sparsePatterns", {
  scope: projectKey(project),
  projectScoped: true,
  open: () => setProjectSettingsTarget(project.envId, project.projectId),
  context: project.name,
  keywords: [project.name, "Git", "sparse checkout"],
});

const extraFoldersEntry = (project: ProjectView) => settingText("settings.workspace.extraFolders", {
  scope: projectKey(project),
  projectScoped: true,
  open: () => setProjectSettingsTarget(project.envId, project.projectId),
  context: project.name,
  keywords: [project.name, "add-dir", "writable roots"],
});

const location = settingText("settings.worktree.location", { aliases: ["settings.worktree.resetLocation"] });
const cloneBase = settingText("clone.baseDirectory");
const cloneLayout = settingText("clone.hostFolders");
export const submodulesEntry = settingText("settings.worktree.submodules", { keywords: ["git", "submodule", "recursive", "top-level"] });
const submoduleWireValues: Record<WorktreeSubmodules, string> = {
  recursive: "recursive", topLevel: "top-level", none: "none",
};

export const workspacesRows = () => [branchNamingEntry, addWorkspace, ...settingsProjects().flatMap((project) => [workspaceEntry(project), sparsePatternsEntry(project), extraFoldersEntry(project)]), cloneBase, cloneLayout, location, startFromOriginEntry, submodulesEntry, ...worktreeRows()];

function WorkspaceRow(props: { project: ProjectView }) {
  const fallbackAgent = () => agentOf(settingsIn(props.project.envId).defaultAgentId, props.project.envId)?.name ?? "";
  return (
    <Row
      entry={workspaceEntry(props.project)}
      title={props.project.name}
      description={props.project.envId === LOCAL
        ? shortPath(props.project.workspaceRoot)
        : t("settings.workspace.onEnvironment", { env: environmentName(environmentOf(props.project.envId)), path: props.project.workspaceRoot })}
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
        disabled={!hasPermission(props.project.envId, "operate")}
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
        trigger={<MenuIconTrigger icon="more" size={26} iconSize={14} testID={`workspace-${props.project.projectId}-more`} />}
      >
        <MenuItem label={t("settings.workspace.rename")} disabled={!hasPermission(props.project.envId, "operate")} onSelect={() => startRename(projectKey(props.project), "settings")} />
        <If when={props.project.envId === LOCAL}>
          <MenuItem label={desktopText("settings.workspace.reveal")} onSelect={() => reveal(props.project.workspaceRoot)} />
        </If>
        <MenuItem label={t("settings.repository.title")} onSelect={() => openRepositorySettings(props.project.envId, props.project.projectId)} />
        <MenuItem label={sparsePatternsEntry(props.project).label()} testID="workspace-menu-sparse-patterns"
          onSelect={() => {
            setProjectSettingsTarget(props.project.envId, props.project.projectId);
            openSetting("workspaces", sparsePatternsEntry(props.project).id);
          }} />
        <MenuItem label={extraFoldersEntry(props.project).label()} testID="workspace-menu-extra-folders"
          onSelect={() => {
            setProjectSettingsTarget(props.project.envId, props.project.projectId);
            openSetting("workspaces", extraFoldersEntry(props.project).id);
          }} />
        <MenuSeparator />
        <MenuItem
          label={t("settings.workspace.remove")}
          disabled={!hasPermission(props.project.envId, "operate")}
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
      reset={{ visible: !!props.project.worktreeSparsePatternsPath, disabled: !hasPermission(props.project.envId, "operate"), save: () => save(null) }}>
      <TextField testID="setting-worktree-sparse-patterns" label={entry().label()}
        value={props.project.worktreeSparsePatternsPath ?? ""} placeholder={t("settings.workspace.sparsePatternsPlaceholder")}
        mono width="small" disabled={!hasPermission(props.project.envId, "operate")} onCommit={(value) => persist(save(value.trim() || null))} />
    </Row>
  );
}

function ExtraFoldersRow(props: { project: ProjectView }) {
  const entry = () => extraFoldersEntry(props.project);
  const choosing = signal(false);
  const allowed = () => hasPermission(props.project.envId, "operate");
  const save = (folders: TrackedFolderView[]) => persist(setProjectTrackedFolders(props.project, folders));
  const choice = (): FolderChoice | null => choosing() ? {
    envId: props.project.envId,
    start: folderOf(props.project.workspaceRoot) || "/",
    title: t("addProject.chooseExtra"),
    confirm: t("addProject.addHere"),
    onChoose: (path) => {
      const next = trackFolder(props.project.trackedFolders, props.project.workspaceRoot, path);
      if (typeof next === "string") return next;
      choosing.set(false);
      save(next);
    },
  } : null;
  return (
    <>
      <Row entry={entry()} description={t("addProject.extraTip")} testID={`workspace-${props.project.projectId}-extra`}
        body={props.project.trackedFolders.length ? (
          <View class="gap-1.5">
            <Each of={props.project.trackedFolders} key={(folder) => folder.path}>
              {(folder, index) => (
                <TrackedFolderLine folder={folder()} testID={`workspace-${props.project.projectId}-extra-${index()}`} disabled={!allowed()}
                  onRemove={() => save(props.project.trackedFolders.filter((item) => item.path !== folder().path))} />
              )}
            </Each>
          </View>
        ) : undefined}>
        <Button variant="outline" icon="plus" label={t("addProject.addExtra")} disabled={!allowed()} testID={`workspace-${props.project.projectId}-extra-add`}
          onPress={() => choosing.set(true)} />
      </Row>
      <FolderChooserDialog choice={choice()} onClose={() => choosing.set(false)} />
    </>
  );
}

function WorktreeLocation() {
  const refused = failureSlot();
  const locationFailure = (code: FailureCode | null | undefined) =>
    code === "invalidParams" ? t("settings.worktree.invalidLocation") : failureText(code);
  const commit = (value: string) => {
    if (settingsWritable()) persist(saveWorktreesDirectory(settingsTarget(), value), locationFailure);
  };
  const reset = () => {
    if (settingsWritable()) persist(saveWorktreesDirectory(settingsTarget(), ""), locationFailure);
  };
  return (
    <SettingGroup label={t("settings.worktree.creation")}>
      <Row entry={location} description={t("settings.worktree.locationHint")} status={errorStatus(refused.text())}>
        <TextField
          testID="worktrees-location"
          label={t("settings.worktree.location")}
          placeholder={t("settings.worktree.defaultLocation")}
          value={scopedSettings().worktreesDirectory}
          width="small"
          mono
          disabled={!settingsWritable()}
          failure={refused}
          onCommit={commit}
        />
        <If when={scopedSettings().worktreesDirectory !== ""}>
          <Button
            label={t("settings.worktree.reset")}
            accessibilityLabel={t("settings.worktree.resetLocation")}
            testID="worktrees-location-reset"
            disabled={!settingsWritable()}
            onPress={reset}
          />
        </If>
      </Row>
      <StartFromOriginRow machineOnly />
      <SettingDisclosure title={t("settings.provider.advanced")} testID="settings-worktree-advanced" targeted={targetRow() === submodulesEntry.id}>
        <SelectRow<WorktreeSubmodules>
          entry={submodulesEntry}
          description={t("settings.worktree.submodulesHint")}
          testID="setting-worktree-submodules"
          value={scopedSettings().worktreeSubmodules}
          disabled={!settingsWritable()}
          options={[
            { value: "recursive", label: t("settings.worktree.submodulesRecursive") },
            { value: "topLevel", label: t("settings.worktree.submodulesTopLevel") },
            { value: "none", label: t("settings.worktree.submodulesSkip") },
          ]}
          save={(mode) => updateSettingsIn(settingsTarget(), { worktree_submodules: submoduleWireValues[mode] })}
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
          width="small" mono value={scopedSettings().addProjectBaseDirectory} disabled={!settingsWritable()}
          onCommit={(directory) => persist(updateSettingsIn(settingsTarget(), { add_project_base_directory: directory }))} />
      </Row>
      <SwitchRow entry={cloneLayout} testID="setting-clone-host-folders" description={t("clone.hostFoldersHint")}
        checked={scopedSettings().ghqCloneLayout} disabled={!settingsWritable()}
        save={(enabled) => updateSettingsIn(settingsTarget(), { ghq_clone_layout: enabled })} />
    </SettingGroup>
  );
}

export function WorkspacesPage() {
  const projects = computed(() => {
    if (settingsProjectId() === null) return settingsProjects();
    const selected = settingsProject();
    return selected ? [selected] : [];
  });
  return (
    <View testID="settings-page-workspaces">
      <SettingsHeader
        title={t("settings.page.workspaces")}
        titleTrailing={<SettingsScope projectTestID="setting-branch-naming-scope" />}
        description={t("settings.workspacesHint")}
        trailing={
          <Target entry={addWorkspace}>
            <Button variant="outline" icon="plus" label={addWorkspace.label()} disabled={!hasPermission(settingsTarget(), "operate") || settingsProjectId() !== null} onPress={() => addProjectIn(settingsTarget())} testID="workspace-add" />
          </Target>
        }
      />
      <If when={showWorktreeSettingsFirst() && settingsProjectId() === null}><WorktreeManagement /></If>
      <SettingGroup>
        <If when={projects().length > 0} else={<SettingRow title={t("settings.workspace.none")} description={t("settings.workspace.noneHint")} />}>
          <VirtualRows each={projects()} keyExtractor={projectKey} estimatedItemSize={61}>
            {(project) => (
              <>
                <WorkspaceRow project={project()} />
                <If when={targetRow() === sparsePatternsEntry(project()).id}>
                  <SparsePatternsRow project={project()} />
                </If>
                <If when={settingsProjectId() !== null || project().trackedFolders.length > 0 || targetRow() === extraFoldersEntry(project()).id}>
                  <ExtraFoldersRow project={project()} />
                </If>
              </>
            )}
          </VirtualRows>
        </If>
      </SettingGroup>
      <If when={settingsProjectId() === null}>
        <CloneLocation />
        <WorktreeLocation />
      </If>
      <If when={settingsProjectId() === null || settingsProject()}><BranchNaming /></If>
      <If when={!showWorktreeSettingsFirst() && settingsProjectId() === null}><WorktreeManagement /></If>
    </View>
  );
}
