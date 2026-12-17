import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { pickerSelection } from "../../store/models";
import { rememberModel } from "../../store/settings";
import { agentsIn, canSend, isLive, NO_WORKSPACE, projectKey } from "../../store/session";
import {
  clearDraftAgent,
  clearDraftIssue,
  draftIssue,
  clearDraftWorkspaceSeed,
  draftAgentId,
  draftWorkspaceSeed,
  draftSession,
  newDraftRevision,
  newThreadEnv,
  newThreadKey as draftKey,
  newThreadProject as chosenProject,
  newThreadSelection,
  newThreadPermission,
  newThreadUsesScratch as noWorkspace,
  preferredProject,
  setNewThreadTarget,
  type ProjectTarget,
} from "../../store/selection";
import { ensureScratchProject } from "../../store/threads";
import { draftAttachments, draftOf, setDraft } from "../../shared/drafts";
import type { LaunchChoice } from "../../store/launches";
import { watch } from "../../lib/reactive";
import type { AgentView, BranchEntryView, ModelSelectionView, PermissionMode, ProjectView, WorkspaceRequest, WorktreeOptionsView } from "../../store/types";
import type { IconName } from "../../ui/icons";
import { Icon } from "../../ui/Icon";
import { ListItem } from "../../ui/ListItem";
import { columnWidth, composerGutter, composerInset } from "../../ui/layout";
import { contextTriggerFrame, Menu, MenuItem, MenuTrigger } from "../../ui/Menu";
import { CapsuleControls } from "../../ui/styles";
import { Button } from "../../ui/Button";
import { Txt } from "../../ui/Txt";
import { ComposerBar } from "../composer/ComposerBar";
import { supportedMode } from "../composer/permission";
import { ModelPicker } from "../composer/ModelPicker";
import { reportAsync } from "../../shared/feedback";
import { ContextToggle } from "../../ui/ContextToggle";
import { addProjectIn } from "./actions";
import { initializeGit, type GitInitTarget } from "../workbench/git";
import { CloneProgress, pendingClone } from "./CloneProgress";
import { createNewThreadGitOptions } from "./git";
import { applyBranch, RefPalette } from "../workbench/BranchPicker";
import { loadProjectBranches, pickProjectBranch } from "../../store/workbench";
import { Popover, popoverMargin, popoverRoom } from "../../ui/Popover";
import { Switch } from "../../ui/Switch";
import { Shimmer } from "../../ui/motion";
import { launchError, modeChoice, modelChoice, planChoice, workspaceChoice } from "./choices";
import { ProjectPicker, type ProjectChoice } from "./ProjectPicker";
import { BranchSlot, StatusDivider } from "../composer/PlaceLabel";
import { keepDraft } from "./drafts";
import { startLaunch } from "./launch";
import { LaunchFailure } from "./LaunchFailure";

const draft = () => draftOf(draftKey());

type Starter = { id: string; icon: IconName; label: () => string; prompt: () => string };
type PlaceKind = "repository" | "folder" | "none";

const starters: Record<PlaceKind, Starter[]> = {
  repository: [
    { id: "explain", icon: "search", label: () => t("new.starter.explain"), prompt: () => t("new.starter.explainPrompt") },
    { id: "review", icon: "diff", label: () => t("new.starter.review"), prompt: () => t("new.starter.reviewPrompt") },
    { id: "tests", icon: "check-circle", label: () => t("new.starter.tests"), prompt: () => t("new.starter.testsPrompt") },
  ],
  folder: [
    { id: "folder", icon: "search", label: () => t("new.starter.folder"), prompt: () => t("new.starter.folderPrompt") },
    { id: "duplicates", icon: "check-circle", label: () => t("new.starter.duplicates"), prompt: () => t("new.starter.duplicatesPrompt") },
  ],
  none: [
    { id: "research", icon: "search", label: () => t("new.starter.research"), prompt: () => t("new.starter.researchPrompt") },
    { id: "tidy", icon: "chat", label: () => t("new.starter.tidy"), prompt: () => t("new.starter.tidyPrompt") },
  ],
};

const chosenEnv = newThreadEnv;
const draftTarget = () => {
  const project = noWorkspace() ? undefined : chosenProject();
  return project ? projectKey(project) : chosenEnv();
};

const envAgents = () => agentsIn(chosenEnv());

function chosenMode(): PermissionMode {
  const picked = modeChoice();
  const effective = picked?.target === draftTarget() ? picked.mode : newThreadPermission(chosenEnv(), chosenProject()?.projectId);
  return supportedMode(chosenAgent()?.capabilities.permissionModes ?? [], effective);
}

function chosenModel(): ModelSelectionView | undefined {
  const picked = modelChoice();
  const choice = !draftAgentId() && picked?.target === draftTarget() && (picked.revision === newDraftRevision() || draft().trim())
    ? picked.selection : null;
  return choice && envAgents().some((agent) => agent.available && agent.agentId === choice.agentId)
    ? pickerSelection(chosenEnv(), choice.agentId, undefined, choice)
    : newThreadSelection(chosenProject()?.projectId, chosenEnv());
}

function chooseNoWorkspace(envId: string) {
  const previous: ProjectTarget = { envId: chosenEnv(), projectId: preferredProject() };
  setNewThreadTarget({ envId, projectId: NO_WORKSPACE });
  reportAsync(ensureScratchProject(envId).then((result) => {
    if (!result.ok && chosenEnv() === envId && preferredProject() === NO_WORKSPACE) setNewThreadTarget(previous);
    return result;
  }));
}

function choosePlace(choice: ProjectChoice) {
  if (choice.projectId === null) chooseNoWorkspace(choice.envId);
  else setNewThreadTarget({ envId: choice.envId, projectId: choice.projectId });
}

function chosenAgent(): AgentView | undefined {
  const id = chosenModel()?.agentId;
  return envAgents().find((agent) => agent.agentId === id);
}

function ContextLabel(props: { icon: IconName; label: string; loading?: boolean; testID?: string }) {
  const capsule = CapsuleControls();
  return (
    <View testID={props.testID} class={contextTriggerFrame(capsule)}>
      <Icon name={props.icon} size={14} tone="3" />
      <Shimmer active={props.loading === true} value={props.label} class="min-w-0 shrink">
        <Txt size="small" tone="3" lines={1} shrink middle>{props.label}</Txt>
      </Shimmer>
    </View>
  );
}

const existingWorktree = (entry: BranchEntryView | undefined): WorkspaceRequest | undefined =>
  entry?.worktreePath ? { mode: "existingWorktree", path: entry.worktreePath, branch: entry.name, startFromOrigin: false } : undefined;

function BranchMenu(props: {
  project: ProjectView;
  options: WorktreeOptionsView;
  workspace: WorkspaceRequest;
  onChange: (request: WorkspaceRequest) => void;
  onSwitched: () => void;
}) {
  const open = signal(false);
  const capsule = CapsuleControls();
  const base = () => props.workspace.mode === "worktree" ? props.workspace : undefined;
  const label = () => {
    if (props.workspace.mode === "existingWorktree") return props.workspace.branch ?? t("envbar.detached");
    const request = base();
    if (!request) return props.options.currentBranch ?? t("envbar.detached");
    const branch = request.baseRef;
    if (!branch) return t("new.worktree.selectRef");
    const fromRemote = request.startFromOrigin && !branch.remote;
    return fromRemote ? t("new.worktree.fromRemote", { branch: branch.name }) : t("new.worktree.from", { branch: branch.name });
  };
  const choose = async (name: string, create: boolean, remote: boolean, entry?: BranchEntryView) => {
    const request = base();
    if (request) {
      props.onChange({ ...request, baseRef: { name, remote } });
      return true;
    }
    const existing = create ? undefined : existingWorktree(entry);
    if (existing) {
      props.onChange(existing);
      return true;
    }
    if (props.workspace.mode === "existingWorktree") {
      props.onChange({ mode: "worktree", baseRef: { name, remote }, startFromOrigin: props.options.startFromOrigin });
      return true;
    }
    const switched = await applyBranch(() => pickProjectBranch(props.project, name, create));
    if (switched) props.onSwitched();
    return switched;
  };
  const chosen = (entry: BranchEntryView) => {
    const request = props.workspace;
    if (request.mode === "worktree") return entry.name === request.baseRef?.name && entry.remote === request.baseRef?.remote;
    return request.mode === "existingWorktree" && !entry.remote && entry.name === request.branch;
  };
  const offersOrigin = () => base() !== undefined && props.options.hasRemote;
  const room = popoverRoom(open);
  const fit = () => room.fit("top");
  return (
    <Popover open={open()} placement={fit().placement} align="start" margin={popoverMargin()} onOpenChange={(value) => open.set(value)} trigger={
      <View ref={room.ref} testID="new-branch-menu" accessibilityLabel={t("branchPicker.switch")} class={`${contextTriggerFrame(capsule)} cursor-pointer hover:bg-surface-2 aria-expanded:bg-surface-3`}>
        <Icon name="branch" size={14} tone="3" />
        <Txt size="small" tone="3" lines={1} shrink middle>{label()}</Txt>
      </View>
    }>
      <If when={open()}>
        <RefPalette
          scope={JSON.stringify([projectKey(props.project), props.workspace.mode])}
          revision={props.options.currentBranch ?? undefined}
          load={(query, more, refresh) => loadProjectBranches(props.project, query, more, refresh)}
          onChoose={choose}
          locked={false}
          creatable={props.workspace.mode === "root"}
          project={props.project}
          selected={props.workspace.mode === "root" ? undefined : chosen}
          footer={offersOrigin() ? <>
            <Txt size="small" tone="2" grow lines={1}>{t("new.worktree.startFromOrigin")}</Txt>
            <Switch testID="new-worktree-origin" label={t("new.worktree.startFromOrigin")} checked={base()?.startFromOrigin ?? false}
              onChange={(checked) => {
                const request = base();
                if (request) props.onChange({ ...request, startFromOrigin: checked });
              }} />
          </> : undefined}
          anchored
          maxHeight={fit().height}
          testID="new-branch-picker"
          close={() => open.set(false)}
        />
      </If>
    </Popover>
  );
}

function WorktreeToggle(props: { options: WorktreeOptionsView; workspace: WorkspaceRequest; onChange: (request: WorkspaceRequest) => void }) {
  const unborn = () => props.options.branches.length === 0;
  const tip = () => {
    if (unborn()) return t("new.worktree.noCommitsTip");
    const tips: Record<WorkspaceRequest["mode"], () => string> = {
      root: () => t("new.worktree.offTip"),
      worktree: () => t("new.worktree.onTip"),
      existingWorktree: () => t("new.worktree.existingTip"),
    };
    return tips[props.workspace.mode]();
  };
  return (
    <ContextToggle testID="new-worktree-toggle" icon="worktree" label={t("new.worktree.toggle")}
      pressed={props.workspace.mode !== "root"} disabled={unborn()} tip={tip()}
      onChange={(pressed) => props.onChange(pressed
        ? { mode: "worktree", baseRef: props.options.baseRef, startFromOrigin: props.options.startFromOrigin }
        : { mode: "root" })} />
  );
}

function PlainFolder(props: { target: GitInitTarget }) {
  return (
    <Menu label={t("new.git.notUsing")} align="start" placement="top"
      trigger={<MenuTrigger variant="context" testID="new-git-menu" icon="folder" label={t("new.git.notUsing")} />}>
      <MenuItem testID="new-git-initialize" icon="branch" disabled={initializeGit.busy()}
        label={initializeGit.busy() ? t("git.action.initializing") : t("git.action.initialize")}
        onSelect={() => void initializeGit(props.target)} />
    </Menu>
  );
}

function Starters(props: { kind: PlaceKind; onPick: (prompt: string) => void }) {
  return (
    <View testID="new-starters" class="px-[7px] pt-2">
      <Each of={starters[props.kind]} key={(starter) => starter.id}>
        {(starter) => (
          <ListItem
            testID={"new-starter-" + starter().id}
            icon={starter().icon}
            label={starter().label()}
            onPress={() => props.onPick(starter().prompt())}
          />
        )}
      </Each>
    </View>
  );
}

function Compose() {
  const error = () => {
    const problem = launchError();
    if (problem?.key !== draftKey()) return null;
    return problem.uncertain && problem.revision !== newDraftRevision() ? null : problem;
  };
  const insertion = signal<{ id: number; text: string } | undefined>(undefined);
  const { options, prefersWorktree, initTarget, expected: optionsExpected, refetch } = createNewThreadGitOptions();
  const workspace = (): WorkspaceRequest => {
    const seed = draftWorkspaceSeed();
    const preferred = workspaceChoice();
    if (seed && seed.projectId === chosenProject()?.projectId) return seed.request;
    if (preferred?.target === draftTarget()) return preferred.request;
    return prefersWorktree()
      ? { mode: "worktree", baseRef: options()?.baseRef, startFromOrigin: options()?.startFromOrigin }
      : { mode: "root" };
  };
  const chooseWorkspace = (request: WorkspaceRequest) => {
    const projectId = chosenProject()?.projectId;
    if (projectId) {
      clearDraftWorkspaceSeed();
      workspaceChoice.set({ target: draftTarget(), request });
    }
  };
  const placeKind = (): PlaceKind => {
    if (noWorkspace()) return "none";
    return initTarget() ? "folder" : "repository";
  };
  const baseChosen = () => workspace().mode !== "worktree" || workspace().baseRef != null;
  const attachments = () => chosenAgent()?.capabilities.attachments === true;
  const attachKey = draftKey;
  const hasImages = () => draftAttachments(attachKey()).length > 0;
  const draftReady = () => !pendingClone(chosenProject()) && baseChosen() && (draft().trim().length > 0 || hasImages()) && (noWorkspace() || chosenProject() !== undefined) && chosenAgent() !== undefined;
  const ready = () => isLive() && canSend(chosenEnv()) && !error()?.uncertain && draftReady();
  const target = () => (noWorkspace() ? undefined : chosenProject());
  const choice = (): LaunchChoice | undefined => {
    const selection = chosenModel();
    const agent = chosenAgent();
    if (!selection || !agent) return undefined;
    const projectId = target()?.projectId ?? null;
    const issue = draftIssue();
    return {
      envId: chosenEnv(),
      key: draftKey(),
      session: draftSession(),
      projectId,
      agentId: agent.agentId,
      selection,
      permission: chosenMode(),
      plan: planChoice() && agent.capabilities.plan,
      workspace: workspace(),
      issueUrl: issue && issue.projectId === projectId ? issue.url : undefined,
    };
  };
  watch(() => (draft().trim().length > 0 || hasImages() ? choice() : undefined), (written) => {
    if (written) keepDraft(written);
  });
  const submit = (change?: Partial<WorkspaceRequest>) => {
    const chosen = choice();
    if (!ready() || !chosen) return;
    startLaunch({
      target: target()?.name ?? t("new.noWorkspace"),
      text: draft(),
      files: draftAttachments(attachKey()),
      choice: { ...chosen, workspace: { ...chosen.workspace, ...change } },
    });
  };
  const choose = (selection: ModelSelectionView) => {
    const previous = chosenModel();
    const optionsOnly = previous?.agentId === selection.agentId && previous.modelId === selection.modelId;
    modelChoice.set({ target: draftTarget(), revision: newDraftRevision(), selection });
    clearDraftAgent();
    reportAsync(rememberModel(selection, optionsOnly, chosenEnv()));
  };
  return (
    <View class="relative w-full gap-2">
      <View class="pb-4" style={{ paddingHorizontal: composerInset }}>
        <Txt testID="new-title" size="hero" weight="semibold">
          {t("new.title")}
        </Txt>
      </View>
      <If when={chosenProject()}>{(project) => <CloneProgress project={project()} />}</If>
      <If when={workspace().pullRequestCheckout}>
        {(checkout) => (
          <View class="min-w-0 flex-row items-center gap-2 px-4 pb-1" testID="pr-thread-draft">
            <Icon name="pull-request" size={14} tone="3" />
            <Txt size="small" tone="2" lines={1} shrink>
              {t("prThread.draft", {
                number: checkout().pullRequest.number, title: checkout().pullRequest.title, branch: checkout().branch,
              })}
            </Txt>
          </View>
        )}
      </If>
      <If when={draftIssue()?.projectId === chosenProject()?.projectId ? draftIssue() : null}>
        {(issue) => <View class="flex-row items-center gap-1 pb-1">
          <Button label={t("forge.linkedIssue", { number: issue().url.split("/").at(-1) ?? "" })}
            icon="info" variant="outline" accessibilityLabel={t("forge.removeIssue")}
            onPress={clearDraftIssue} testID="forge-draft-issue" />
        </View>}
      </If>
      <ComposerBar
        envId={chosenEnv()}
        project={chosenProject()}
        files={!noWorkspace()}
        agentId={chosenAgent()?.agentId}
        planID="new-plan-mode"
        plan={chosenAgent()?.capabilities.plan ? { active: planChoice(), onChange: (plan) => planChoice.set(plan) } : undefined}
        inputID="new-input"
        barID="new-composer-bar"
        plusID="new-plus-menu"
        sendID="new-send"
        attachments={attachments()}
        attachKey={attachKey()}
        draft={draft()}
        placeholder={t("new.placeholder")}
        autoFocus
        roomy
        insertion={insertion()}
        disabled={!ready()}
        onChange={(value, edit) => setDraft(draftKey(), value, edit)}
        onSend={() => submit()}
        controlsBelow
        controlsTestID="new-status-line"
        statusLeading={
          <>
            <ProjectPicker envId={chosenEnv()} project={chosenProject()} scratch={noWorkspace()} onChoose={choosePlace} onAdd={addProjectIn} />
            <If when={noWorkspace() ? undefined : chosenProject()}>
              {(project) => (
                <If when={options()?.repository ? options() : undefined} else={
                  <>
                    <If when={optionsExpected() && options() === undefined}>
                      <StatusDivider />
                      <ContextLabel testID="new-git-loading" icon="branch" label={t("branchPicker.loading")} loading />
                    </If>
                    <If when={initTarget()}>
                      {(target) => <>
                        <StatusDivider />
                        <PlainFolder target={target()} />
                      </>}
                    </If>
                  </>
                }>
                  {(available) => <>
                    <StatusDivider />
                    <BranchSlot>
                      <BranchMenu project={project()} options={available()} workspace={workspace()} onChange={chooseWorkspace} onSwitched={refetch} />
                    </BranchSlot>
                    <WorktreeToggle options={available()} workspace={workspace()} onChange={chooseWorkspace} />
                  </>}
                </If>
              )}
            </If>
          </>
        }
        picker={(panel) => (
          <ModelPicker
            panel={panel}
            owner={draftTarget()}
            catalog={envAgents()}
            envId={chosenEnv()}
            testID="new-agent-menu"
            agentTestID="new-agent"
            selection={chosenModel()}
            permission={chosenMode()}
            onChoose={choose}
            onPermission={(mode) => modeChoice.set({ target: draftTarget(), mode })}
          />
        )}
      />
      <View class="absolute left-0 right-0 top-full gap-2 pt-2">
        <If when={optionsExpected() && options() === null}>
          <View class="flex-row flex-wrap items-center gap-2 px-[15px]">
            <Txt size="small" tone="warning" shrink>{t("new.worktree.optionsFailed")}</Txt>
            <Button label={t("new.worktree.retry")} onPress={refetch} />
            <If when={workspace().mode !== "root"}>
              <Button label={t("new.worktree.current")} onPress={() => chooseWorkspace({ mode: "root" })} />
            </If>
          </View>
        </If>
        <If when={error()}>
          {(problem) => (
            <View class="px-[15px]">
              <LaunchFailure problem={problem()} disabled={!ready()} onRetry={() => submit()} onUseLocalBase={() => submit({ startFromOrigin: false })} />
            </View>
          )}
        </If>
        <If when={draft().length === 0}>
          <Starters kind={placeKind()} onPick={(text) => insertion.set({ id: (insertion()?.id ?? 0) + 1, text })} />
        </If>
      </View>
    </View>
  );
}

export function NewThread() {
  return (
    <View class={`flex-1 justify-center pb-16 ${composerGutter}`}>
      <View class="w-full self-center" style={{ maxWidth: columnWidth }}>
        <Compose />
      </View>
    </View>
  );
}
