import { batch, computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { pickerSelection } from "../../store/models";
import { rememberModel } from "../../store/settings";
import { agentsIn, canSend, environmentOf, hasPermission, isLive, isOnline, lacksAgent, NO_WORKSPACE, projectKey } from "../../store/session";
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
  retargetNewDraft,
  setNewThreadTarget,
  type ProjectTarget,
} from "../../store/selection";
import { ensureScratchProject } from "../../store/threads";
import { draftAttachments, draftOf, draftsChanged, setDraft } from "../../shared/drafts";
import { askConfirm } from "../../shared/confirm";
import { noticeFailed } from "../../shared/notices";
import { groupName, machineName } from "../../shared/names";
import type { LaunchChoice } from "../../store/launches";
import { watch } from "../../lib/reactive";
import type { AgentView, BranchEntryView, ModelSelectionView, PermissionMode, ProjectView, WorkspaceRequest, WorktreeOptionsView } from "../../store/types";
import type { IconName } from "../../ui/icons";
import { Icon } from "../../ui/Icon";
import { chatColumn } from "../../ui/appearance";
import { composerGutter, composerInset } from "../../ui/layout";
import { contextTriggerFrame, Menu, MenuItem, MenuTrigger } from "../../ui/Menu";
import { CapsuleControls, contextFill } from "../../ui/styles";
import { Button } from "../../ui/Button";
import { NoticeChips, type NoticeChip } from "../../ui/NoticeChips";
import { Txt } from "../../ui/Txt";
import { ComposerBar } from "../composer/ComposerBar";
import { draftsChip } from "../composer/noticeChips";
import { supportedMode } from "../composer/permission";
import { ModelPicker } from "../composer/ModelPicker";
import { inBackground, reportAsync } from "../../shared/feedback";
import { ContextToggle } from "../../ui/ContextToggle";
import { addProjectTarget } from "./actions";
import { initializeGit, type GitInitTarget } from "../workbench/git";
import { appAccessChip } from "./appAccess";
import { openMachineAgents } from "../settings/navigation";
import { CloneProgress, pendingClone } from "./CloneProgress";
import { createNewThreadGitOptions } from "./git";
import { applyBranch, RefPalette } from "../workbench/BranchPicker";
import { knownProjectBranches, loadProjectBranches, pickProjectBranch } from "../../store/workbench";
import { Popover, popoverMargin, popoverRoom } from "../../ui/Popover";
import { Switch } from "../../ui/Switch";
import { glide, Shimmer } from "../../ui/motion";
import { choiceTarget, launchError, modeChoice, modelChoice, planChoice, selectDraftModel, workspaceChoice } from "./choices";
import { ProjectPicker, type ProjectChoice } from "./ProjectPicker";
import { BranchSlot } from "../composer/PlaceLabel";
import { keepDraft } from "./drafts";
import { startLaunch } from "./launch";
import { LaunchFailure } from "./LaunchFailure";

const draft = () => draftOf(draftKey());

const chosenEnv = newThreadEnv;
const draftPlace = (): ProjectChoice => ({ envId: chosenEnv(), projectId: noWorkspace() ? null : chosenProject()?.projectId ?? null });
const draftTarget = () => choiceTarget(draftPlace());

const envAgents = () => agentsIn(chosenEnv());

function chosenMode(): PermissionMode {
  const picked = modeChoice();
  const effective = picked?.target === draftTarget() ? picked.mode : newThreadPermission(chosenEnv(), chosenProject()?.projectId);
  return supportedMode(chosenAgent()?.capabilities.permissionModes ?? [], effective);
}

function chosenModel(): ModelSelectionView | undefined {
  const choice = draftAgentId() ? undefined : modelChoice(draftTarget());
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

async function choosePlace(choice: ProjectChoice) {
  const { envId, projectId } = choice;
  if (!hasPermission(envId, "operate")) return;
  if (envId === chosenEnv()) {
    if (projectId === null) chooseNoWorkspace(envId);
    else setNewThreadTarget({ envId, projectId });
    return;
  }
  const previous = draftKey();
  const files = draftAttachments(previous);
  if (files.length) {
    const accepted = await askConfirm({
      title: t("new.moveFiles", { name: machineName(environmentOf(envId)) }),
      body: t("new.moveFilesHint"), action: t("new.uploadAndSwitch"),
    });
    if (!accepted || draftKey() !== previous || !hasPermission(envId, "operate")) return;
  }
  batch(() => {
    if (!retargetNewDraft({ envId, projectId: projectId ?? NO_WORKSPACE })) {
      noticeFailed(() => t("new.draftBound"));
      return;
    }
    draftsChanged();
  });
}

function chosenAgent(): AgentView | undefined {
  const id = chosenModel()?.agentId;
  return envAgents().find((agent) => agent.agentId === id);
}

function ContextLabel(props: { icon: IconName; label: string; loading?: boolean; testID?: string }) {
  const capsule = CapsuleControls();
  return (
    <View testID={props.testID} class={contextTriggerFrame(capsule)}>
      <Icon name={props.icon} size={16} tone="3" />
      <Shimmer active={props.loading === true} value={props.label} class="min-w-0 shrink"
        glow={<Txt size="small" tone="1" lines={1} shrink middle>{props.label}</Txt>}>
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
    return request.startFromOrigin && !branch.remote ? t("new.worktree.latest", { branch: branch.name }) : branch.name;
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
  const offersOrigin = computed(() => base() !== undefined && props.options.hasRemote);
  const room = popoverRoom(open);
  const fit = () => room.fit("top");
  return (
    <Popover open={open()} placement={fit().placement} align="start" size="large" picker margin={popoverMargin()} onOpenChange={(value) => open.set(value)} trigger={
      <View ref={room.ref} testID="new-branch-menu" accessibilityLabel={t("branchPicker.switch")} class={`${contextTriggerFrame(capsule)} ${contextFill}`}>
        <Icon name={props.workspace.mode === "root" ? "branch" : "worktree"} size={16} tone="3" />
        <Txt size="small" tone="3" lines={1} shrink middle>{label()}</Txt>
      </View>
    }>
      <If when={open()}>
        <RefPalette
          scope={JSON.stringify([projectKey(props.project), props.workspace.mode])}
          revision={props.options.currentBranch ?? undefined}
          known={(query) => knownProjectBranches(props.project, query)}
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
    <ContextToggle testID="new-worktree-toggle" label={t("new.worktree.toggle")}
      pressed={props.workspace.mode !== "root"} disabled={unborn()} tip={tip()}
      onChange={(pressed) => props.onChange(pressed
        ? { mode: "worktree", baseRef: props.options.baseRef, startFromOrigin: props.options.startFromOrigin }
        : { mode: "root" })} />
  );
}

function PlainFolder(props: { target: GitInitTarget }) {
  return (
    <Menu label={t("new.git.notUsing")} align="start" placement="top"
      trigger={<MenuTrigger variant="context" testID="new-git-menu" icon="branch" label={t("new.git.notUsing")} />}>
      <MenuItem testID="new-git-initialize" icon="branch" disabled={initializeGit.busy()}
        label={initializeGit.busy() ? t("git.action.initializing") : t("git.action.initialize")}
        onSelect={() => void initializeGit(props.target)} />
    </Menu>
  );
}

function Compose() {
  const error = () => {
    const problem = launchError();
    if (problem?.key !== draftKey()) return null;
    return problem.uncertain && problem.revision !== newDraftRevision() ? null : problem;
  };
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
  const flow = glide(() => JSON.stringify(workspace()), draftTarget, 180);
  const baseChosen = () => workspace().mode !== "worktree" || workspace().baseRef != null;
  const attachments = () => chosenAgent()?.capabilities.attachments === true;
  const attachKey = draftKey;
  const hasImages = () => draftAttachments(attachKey()).length > 0;
  const draftReady = () => !pendingClone(chosenProject()) && baseChosen() && (draft().trim().length > 0 || hasImages()) && (noWorkspace() || chosenProject() !== undefined) && chosenAgent() !== undefined;
  const ready = () => isLive() && canSend(chosenEnv()) && (!isOnline(chosenEnv()) || hasPermission(chosenEnv(), "operate")) && !error()?.uncertain && draftReady();
  const target = () => (noWorkspace() ? undefined : chosenProject());
  const picks = signal(0);
  const addForDraft = (envId: string) => addProjectTarget.set({
    envId, source: "folder", onReady: (projectId, chosen) => void choosePlace({ envId: chosen, projectId }),
  });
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
      target: noWorkspace() ? t("new.noWorkspace") : groupName(target()),
      text: draft(),
      files: draftAttachments(attachKey()),
      choice: { ...chosen, workspace: { ...chosen.workspace, ...change } },
    });
  };
  const choose = (selection: ModelSelectionView) => {
    const previous = chosenModel();
    const optionsOnly = previous?.agentId === selection.agentId && previous.modelId === selection.modelId;
    selectDraftModel(draftTarget(), selection);
    clearDraftAgent();
    inBackground("Could not remember the chosen model", rememberModel(selection, optionsOnly, chosenEnv()));
  };
  const notices = (): NoticeChip[] => {
    const project = chosenProject();
    return [draftsChip("new-drafts-notice"), appAccessChip(project ? projectKey(project) : undefined)].filter((chip) => chip !== undefined);
  };
  return (
    <View class="relative w-full gap-2">
      <View class="items-center pb-4" style={{ paddingHorizontal: composerInset }}>
        <Txt testID="new-title" size="hero" weight="semibold">
          {t("new.title")}
        </Txt>
      </View>
      <If when={chosenProject()}>{(project) => <CloneProgress project={project()} />}</If>
      <If when={notices().length > 0}>
        <View class="-mb-2" style={{ paddingHorizontal: composerInset }}><NoticeChips chips={notices()} identity={draftKey()} testID="new-notice-chips" /></View>
      </If>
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
        disabled={!ready()}
        onChange={(value, edit) => setDraft(draftKey(), value, edit)}
        onSend={() => submit()}
        controlsBelow
        controlsTestID="new-status-line"
        focusOn={picks()}
        statusLeading={
          <View ref={flow} class="min-w-0 flex-1 flex-row items-center gap-1">
            <ProjectPicker envId={chosenEnv()} project={chosenProject()} scratch={noWorkspace()} onChoose={choosePlace}
              onClear={() => chooseNoWorkspace(chosenEnv())} onAdd={addForDraft} onDone={() => picks.update((count) => count + 1)} />
            <If when={noWorkspace() ? undefined : chosenProject()}>
              {(project) => (
                <If when={options()?.repository ? options() : undefined} else={
                  <>
                    <If when={optionsExpected() && options() === undefined && isOnline(chosenEnv())}>
                      <ContextLabel testID="new-git-loading" icon="branch" label={t("branchPicker.loading")} loading />
                    </If>
                    <If when={initTarget()}>
                      {(target) => <PlainFolder target={target()} />}
                    </If>
                  </>
                }>
                  {(available) => <>
                    <BranchSlot>
                      <BranchMenu project={project()} options={available()} workspace={workspace()} onChange={chooseWorkspace} onSwitched={refetch} />
                    </BranchSlot>
                    <WorktreeToggle options={available()} workspace={workspace()} onChange={chooseWorkspace} />
                  </>}
                </If>
              )}
            </If>
          </View>
        }
        picker={(panel) => (
          <If when={lacksAgent(chosenEnv()) && hasPermission(chosenEnv(), "providersManage")} else={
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
          }>
            <Button variant="ghost" label={t("add.ready.setUpAgent")} testID="new-set-up-agent" onPress={() => openMachineAgents(chosenEnv())} />
          </If>
        )}
      />
      <View class="absolute left-0 right-0 top-full gap-2 pt-2">
        <If when={optionsExpected() && options() === null}>
          <View class="flex-row flex-wrap items-center gap-2 px-4">
            <Txt size="small" tone="warning" shrink>{t("new.worktree.optionsFailed")}</Txt>
            <Button label={t("new.worktree.retry")} onPress={refetch} />
            <If when={workspace().mode !== "root"}>
              <Button label={t("new.worktree.current")} onPress={() => chooseWorkspace({ mode: "root" })} />
            </If>
          </View>
        </If>
        <If when={error()}>
          {(problem) => (
            <View class="px-4">
              <LaunchFailure problem={problem()} disabled={!ready()} onRetry={() => submit()} onUseLocalBase={() => submit({ startFromOrigin: false })} />
            </View>
          )}
        </If>
      </View>
    </View>
  );
}

export function NewThread() {
  return (
    <View class={`flex-1 justify-center pb-16 ${composerGutter}`}>
      <View class="w-full self-center" style={{ maxWidth: chatColumn() }}>
        <Compose />
      </View>
    </View>
  );
}
