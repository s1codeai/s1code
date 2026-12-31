import { computed, context, signal, View, type Signal } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import type { GitQuickAction, ThreadView } from "../../store/types";
import { canWriteSourceControl, isOnline, rootOf } from "../../store/session";
import { Dialog } from "../../ui/Dialog";
import { Button } from "../../ui/Button";
import { MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { SplitRow, type SplitLayout } from "../../ui/SplitRow";
import { errorStatus, StatusLine } from "../../ui/Status";
import { callout } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { CommandOutput, CommitDialog, GitProgress, phaseLabels } from "./CommitDialog";
import { initializeGit, refreshGitState, threadGitInitTarget } from "./git";
import { createGitActions, quickActions, quickResults, type GitActionsState } from "./gitFlow";
import { PublishRepositoryDialog } from "./PublishRepositoryDialog";

type PublishTarget = { key: string; thread: ThreadView; envId: string; cwd: string };

export type GitControls = {
  thread: () => ThreadView;
  git: GitActionsState;
  pushOutputOpen: Signal<boolean>;
  publishTarget: Signal<PublishTarget | null>;
  activePublish: () => PublishTarget | null;
  openPublish: () => void;
};

export function createGitControls(thread: () => ThreadView, keepInfo = false, listsPull?: () => boolean): GitControls {
  const git = createGitActions(thread, keepInfo, listsPull);
  const writable = () => canWriteSourceControl(thread());
  const pushOutputOpen = signal(false);
  const publishTarget = signal<PublishTarget | null>(null);
  const activePublish = () => {
    const target = publishTarget();
    return target?.key === git.checkoutKey() && writable() ? target : null;
  };
  watch(() => [git.checkoutKey(), writable()] as const, () => {
    if (!activePublish()) publishTarget.set(null);
    pushOutputOpen.set(false);
  });
  const openPublish = () => {
    const current = thread();
    const cwd = rootOf(current);
    if (cwd && writable() && !git.busy() && git.info()?.canPublish) publishTarget.set({ key: git.checkoutKey(), thread: current, envId: current.envId, cwd });
  };
  return { thread, git, pushOutputOpen, publishTarget, activePublish, openPublish };
}

export const ThreadGit = context<GitControls | null>(null);

const initTargetOf = (controls: GitControls) =>
  controls.git.choice() === "initialize" ? threadGitInitTarget(controls.thread()) : undefined;

export const hasGitAction = (controls: GitControls) =>
  Boolean(initTargetOf(controls) || controls.git.info()?.repo || (controls.git.checkoutKey() && !controls.git.info()));

export function gitStepReady(controls: GitControls) {
  const { git } = controls;
  if (initTargetOf(controls)) return true;
  if (!hasGitAction(controls)) return false;
  if (git.runningAction() || git.activeProgress() || git.success() || git.failure() || git.settling()) return true;
  return Boolean(git.info()) && git.canPrimary();
}

export function runGitPrimary(controls: GitControls) {
  if (controls.git.choice() === "noRemote") controls.openPublish();
  else void controls.git.primary();
}

const readyActions = new Set<GitQuickAction>(["push", "pushCreatePr", "createPr", "pull"]);

export type GitAttention = { running: boolean; conflicts: boolean; ready: GitQuickAction | null };

export function gitAttention(controls: GitControls): GitAttention {
  const { git } = controls;
  const running = Boolean(git.runningAction() || git.activeProgress());
  const action = git.info()?.action;
  const ready = !running && action !== undefined && readyActions.has(action) && git.canPrimary() ? action : null;
  return { running, conflicts: action === "conflicts", ready };
}

function PushOutputDialog(props: { git: GitActionsState; open: boolean; onOpenChange: (open: boolean) => void }) {
  return (
    <Dialog open={props.open && props.git.output() != null} title={t("git.action.output")} dismissLabel={t("common.close")} size="wide"
      testID="git-push-output-dialog" onOpenChange={props.onOpenChange}
      meta={
        <If when={props.git.output()?.upstreamBranch}>
          {(branch) => <Txt size="small" tone="3" lines={1} shrink>{t("git.action.upstream", { branch: branch() })}</Txt>}
        </If>
      }>
      <If when={props.git.output()}>
        {(output) => (
          <View class={`min-w-0 gap-2 ${callout}`}>
            <GitProgress actions={props.git.pushProgress()} />
            <If when={!props.git.pushProgress().some((action) => action.lines.length > 0)}>
              <CommandOutput result={output()} />
            </If>
          </View>
        )}
      </If>
    </Dialog>
  );
}

export function gitLook(controls: GitControls, diffPane = false) {
  const { git } = controls;
  const thread = () => controls.thread();
  const writable = () => canWriteSourceControl(thread());
  const quick = () => quickActions[git.choice()];
  const running = () => git.runningAction();
  const pending = () => Boolean(running() || git.activeProgress());
  const step = () => {
    const label = git.activeProgress()?.label;
    return label ? phaseLabels[label]() : undefined;
  };
  const title = () => {
    const action = running();
    const phase = diffPane ? undefined : step();
    if (phase) return phase;
    if (action) {
      return action === "pull" && !diffPane ? t("git.progress.pulling") : quickActions[action].label();
    }
    return git.success()?.title() ?? (git.loading() ? t("git.action.loading") : quick().label());
  };
  const result = () => running() ? undefined : git.success()?.description?.() || undefined;
  const refused = () => pending() ? undefined : git.failure();
  const hint = () => {
    if (!isOnline(thread().envId)) return t("failure.disconnected");
    if (pending()) return diffPane ? step() ?? (running() === "pull" ? t("git.progress.pulling") : undefined) : undefined;
    if (git.busy()) return t("git.action.busy");
    if (refused()) return refused();
    if (git.success()) return result();
    if (git.loading()) return undefined;
    if (!writable() && !git.canPrimary()) return t("sharing.access.readOnly");
    if (git.info()?.unresolvedConflicts) return t("git.action.error.unresolvedConflicts");
    if (git.info()?.merging) return t("git.action.mergeFullIndex");
    if (git.info()?.canCommit && !git.info()?.canGenerate) return t("git.action.reviewMessage");
    return quick().hint?.() ?? quick().tip?.();
  };
  const offersPush = () => git.info()?.hasRemote === true;
  const offersPr = () => offersPush() && thread().gitStatus?.pr?.state !== "open";
  const offersPublish = () => !offersPush() && git.info()?.canPublish === true;
  const notice = () => {
    if (git.choice() === "detached") return t("git.menu.detachedNotice");
    return git.choice() === "pull" ? t("git.menu.behindNotice") : undefined;
  };
  const hasMenu = () => {
    const info = git.info();
    if (!info || !writable()) return false;
    return info.canCommit || (offersPush() && info.canPush) || (offersPr() && info.canCreatePr) || offersPublish()
      || notice() !== undefined || git.output() != null;
  };
  const refresh = () => diffPane ? git.refreshInfo() : refreshGitState(thread());
  const initTarget = () => initTargetOf(controls);
  const initLabel = () => initializeGit.busy() ? t("git.action.initializing") : quick().label();
  const initialize = () => {
    const current = initTarget();
    if (current && !initializeGit.busy()) void initializeGit(current);
  };
  return {
    writable, quick, running, pending, step, title, result, refused, hint, offersPush, offersPr, offersPublish, notice, hasMenu, refresh,
    initTarget, initLabel, initialize,
  };
}

export function GitMenuItems(props: { controls: GitControls; scope: "changes" | "tools" }) {
  const git = props.controls.git;
  const look = gitLook(props.controls, props.scope === "changes");
  const id = (name: string) => `${props.scope}-git-${name}`;
  const commitHint = () => {
    if (git.info()?.canCommit) return undefined;
    return git.choice() === "detached" ? t("git.action.detached") : t("git.menu.cleanTree");
  };
  return (
    <>
      <MenuItem testID={id("action-commit-only")} icon="commit" label={t("git.action.commit")} asks disabled={git.busy() || !git.info()?.canCommit}
        hint={commitHint()}
        onSelect={() => void git.commitOnly()} />
      <If when={look.offersPush()}>
        <MenuItem testID={id("action-push-only")} icon="push" label={t("git.action.push")} disabled={git.busy() || !git.info()?.canPush}
          hint={git.info()?.canPush ? undefined : look.quick().pushHint()}
          onSelect={() => void git.pushOnly()} />
      </If>
      <If when={look.offersPr()}>
        <MenuItem testID={id("action-create-pr")} icon="pull-request" label={t("git.action.createPr")}
          disabled={git.busy() || !git.info()?.canCreatePr}
          hint={git.info()?.canCreatePr ? undefined : t("git.menu.prUnavailable")}
          onSelect={() => void git.createPr()} />
      </If>
      <If when={look.offersPublish()}>
        <MenuItem testID={id("action-publish")} icon="push" label={t("repository.publish")} asks
          disabled={git.busy()} onSelect={props.controls.openPublish} />
      </If>
      <If when={look.notice()}>
        {(text) => <MenuNote text={text()} tone="warning" testID={id("action-notice")} />}
      </If>
      <If when={git.output()}>
        <MenuSeparator />
        <MenuItem testID={id("push-output")} icon="terminal" label={t("git.action.output")} onSelect={() => props.controls.pushOutputOpen.set(true)} />
      </If>
    </>
  );
}

export function GitActionButton(props: {
  controls: GitControls; scope: "changes" | "tools"; layout?: SplitLayout; disabled?: boolean; compact?: boolean;
}) {
  const git = props.controls.git;
  const diffPane = props.scope === "changes";
  const look = gitLook(props.controls, diffPane);
  const { quick, running, pending, title, result, refused } = look;
  const offline = () => !isOnline(props.controls.thread().envId);
  const row = () => props.layout !== undefined && props.layout !== "button";
  const anchor = computed<GitQuickAction>((previous) =>
    running() ?? (previous !== undefined && (git.success() || refused()) ? previous : git.choice()));
  const widths = () => {
    const action = anchor();
    return [quickActions[action].label(), ...quickResults[action](), title()];
  };
  const id = (name: string) => `${props.scope}-git-${name}`;
  const menuLabel = () => t("git.action.options");
  return (
    <>
      <If when={look.initTarget()}>
        <If when={row()} else={
          <Button icon={quick().icon} variant="outline" testID={id("action-initialize")} disabled={props.disabled || initializeGit.busy()} labels={diffPane ? [quick().label(), t("git.action.initializing")] : undefined} label={look.initLabel()} onPress={look.initialize} />
        }>
          <SplitRow layout={props.layout} icon={quick().icon} label={look.initLabel()} testID={id("action-initialize")} disabled={initializeGit.busy()}
            busy={initializeGit.busy()} menuLabel={menuLabel()} menuHidden onPress={look.initialize}>{null}</SplitRow>
        </If>
      </If>
      <If when={git.info()?.repo || (git.checkoutKey() && !git.info())}>
        <View class="min-w-0 shrink" classList={{ "w-full gap-1": row(), "flex-row items-center gap-2": !row() }} testID={id("actions")}>
          <If when={!diffPane && !row() ? refused() : undefined} else={
            <If when={!diffPane && !row() && result()}>
              {(text) => <Txt testID={id("result")} size="small" tone="3" lines={1} shrink middle>{text()}</Txt>}
            </If>
          }>
            {(text) => <View class="min-w-0 shrink"><StatusLine status={errorStatus(text(), { testID: id("refused") })} /></View>}
          </If>
          <SplitRow
            layout={props.layout}
            icon={git.success() ? "check" : quick().icon}
            label={title()}
            labels={diffPane ? widths() : undefined}
            compact={props.compact}
            detail={<If when={!diffPane && running() && git.elapsed() > 0}>
              <Txt size="small" tone="3" tabular>{t("git.action.elapsed", { seconds: git.elapsed() })}</Txt>
            </If>}
            tooltip={look.hint()}
            disabled={props.disabled || offline() || git.busy() || !git.canPrimary() || Boolean(git.success())}
            testID={id("action-primary")}
            menuLabel={menuLabel()}
            menuTooltip={offline() ? t("failure.disconnected") : menuLabel()}
            menuDisabled={props.disabled || offline() || git.busy() || !look.hasMenu()}
            menuHidden={!diffPane && pending()}
            onMenuOpen={look.refresh}
            triggerTestID={id("action-menu")}
            busy={pending()}
            success={Boolean(git.success())}
            failed={Boolean(refused())}
            steady={git.settling()}
            onPress={() => runGitPrimary(props.controls)}
          >
            <GitMenuItems controls={props.controls} scope={props.scope} />
          </SplitRow>
          <If when={row() ? refused() : undefined}>
            {(text) => <View class="min-w-0 px-2"><StatusLine status={errorStatus(text(), { testID: id("refused") })} multiline /></View>}
          </If>
        </View>
      </If>
    </>
  );
}

export function GitActionDialogs(props: { controls: GitControls }) {
  const controls = props.controls;
  return (
    <>
      <CommitDialog git={controls.git} />
      <PushOutputDialog git={controls.git} open={controls.pushOutputOpen()} onOpenChange={(next) => controls.pushOutputOpen.set(next)} />
      <PublishRepositoryDialog target={controls.activePublish()}
        canPublish={() => Boolean(controls.activePublish() && controls.git.info()?.canPublish)}
        onClose={() => controls.publishTarget.set(null)} onChange={(changed) => {
          const target = controls.publishTarget();
          if (target === changed) refreshGitState(target.thread);
        }} />
    </>
  );
}

export function GitActions(props: { thread: ThreadView; disabled: boolean; compact: boolean }) {
  const controls = createGitControls(() => props.thread, true);
  return (
    <>
      <GitActionButton controls={controls} scope="changes" disabled={props.disabled} compact={props.compact} />
      <GitActionDialogs controls={controls} />
    </>
  );
}
