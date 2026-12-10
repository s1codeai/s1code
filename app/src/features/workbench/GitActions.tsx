import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import type { ThreadView } from "../../store/types";
import { isOnline, rootOf } from "../../store/session";
import { Dialog } from "../../ui/Dialog";
import { MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { CommandOutput, CommitDialog, GitProgress, phaseLabels } from "./CommitDialog";
import { DetailRow, SplitRow } from "./DetailsParts";
import { initializeGit, refreshGitState, threadGitInitTarget } from "./git";
import { createGitActions, quickActions, type GitActionsState } from "./gitFlow";
import { PublishRepositoryDialog } from "./PublishRepositoryDialog";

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
          <View class="min-w-0 gap-2 rounded-(--radius-row) bg-surface-2 px-2.5 py-2">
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

export function GitActions(props: { thread: ThreadView; changes?: boolean }) {
  const git = createGitActions(() => props.thread);
  const pushOutputOpen = signal(false);
  const publishTarget = signal<{ key: string; thread: ThreadView; envId: string; cwd: string } | null>(null);
  const activePublish = () => {
    const target = publishTarget();
    return target?.key === git.checkoutKey() && isOnline(props.thread.envId) ? target : null;
  };
  watch(() => [git.checkoutKey(), isOnline(props.thread.envId)] as const, () => {
    if (!activePublish()) publishTarget.set(null);
    pushOutputOpen.set(false);
  });
  const openPublish = () => {
    const thread = props.thread;
    const cwd = rootOf(thread);
    if (cwd && !git.busy() && git.info()?.canPublish) publishTarget.set({ key: git.checkoutKey(), thread, envId: thread.envId, cwd });
  };
  const quick = () => quickActions[git.choice()];
  const running = () => git.runningAction();
  const phase = () => git.progress().find((action) => action.running)?.label;
  const title = () => {
    const action = running();
    if (action) {
      const step = phase();
      if (step) return phaseLabels[step]();
      return action === "pull" ? t("git.progress.pulling") : quickActions[action].label();
    }
    return git.success()?.title() ?? (git.loading() ? t("git.action.loading") : quick().label());
  };
  const result = () => running() ? undefined : git.success()?.description?.() || undefined;
  const id = (name: string) => props.changes ? `changes-git-${name}` : `git-${name}`;
  const hint = () => {
    if (running()) return undefined;
    if (git.busy()) return t("git.action.busy");
    if (git.success()) return result();
    if (git.loading()) return undefined;
    if (git.info()?.unresolvedConflicts) return t("git.action.error.unresolvedConflicts");
    if (git.info()?.canCommit && !git.info()?.canGenerate) return t("git.action.reviewMessage");
    return quick().hint?.() ?? quick().tip?.();
  };
  const hasPullRequest = () => props.thread.gitStatus?.pr?.state === "open";
  const offersPush = () => git.info()?.hasRemote === true;
  const offersPr = () => offersPush() && !hasPullRequest();
  const offersPublish = () => git.info()?.canPublish === true;
  const notice = () => {
    if (git.choice() === "detached") return t("git.menu.detachedNotice");
    return git.choice() === "pull" ? t("git.menu.behindNotice") : undefined;
  };
  const hasMenuContent = () => {
    const info = git.info();
    if (!info) return false;
    return info.canCommit || (offersPush() && info.canPush) || (offersPr() && info.canCreatePr) || offersPublish()
      || notice() !== undefined || git.output() != null;
  };
  const menuLabel = () => t("git.action.options");
  const refresh = () => refreshGitState(props.thread);
  const commitHint = () => {
    if (git.info()?.canCommit) return undefined;
    return git.choice() === "detached" ? t("git.action.detached") : t("git.menu.cleanTree");
  };
  const initTarget = () => git.choice() === "initialize" ? threadGitInitTarget(props.thread) : undefined;
  const repositoryActions = (
    <If when={git.info()?.repo || (git.checkoutKey() && !git.info())}>
      <View class="min-w-0" classList={{ "w-full": !props.changes }} testID={props.changes ? "changes-git-actions" : "details-git-actions"}>
        <SplitRow
          compact={props.changes}
          icon={git.success() ? "check" : quick().icon}
          label={title()}
          note={result()}
          detail={<If when={running() && git.elapsed() > 0}>
            <Txt size="small" tone="3" tabular>{t("git.action.elapsed", { seconds: git.elapsed() })}</Txt>
          </If>}
          tooltip={hint()}
          disabled={git.busy() || !git.canPrimary() || Boolean(git.success())}
          testID={id("action-primary")}
          menuLabel={menuLabel()}
          menuTooltip={menuLabel()}
          menuDisabled={git.busy() || !hasMenuContent()}
          menuHidden={Boolean(running()) && !props.changes}
          onMenuOpen={refresh}
          menuTestID={id("action-options")}
          triggerTestID={id("action-menu")}
          busy={Boolean(running())}
          success={Boolean(git.success())}
          steady={git.settling()}
          onPress={() => git.choice() === "noRemote" ? openPublish() : void git.primary()}
        >
          <MenuItem testID={id("action-commit-only")} icon="commit" label={t("git.action.commit")} disabled={git.busy() || !git.info()?.canCommit}
            hint={commitHint()}
            onSelect={() => void git.commitOnly()} />
          <If when={offersPush()}>
            <MenuItem testID={id("action-push-only")} icon="push" label={t("git.action.push")} disabled={git.busy() || !git.info()?.canPush}
              hint={git.info()?.canPush ? undefined : quick().pushHint()}
              onSelect={() => void git.pushOnly()} />
          </If>
          <If when={offersPr()}>
            <MenuItem testID={id("action-create-pr")} icon="pull-request" label={t("git.action.createPr")}
              disabled={git.busy() || !git.info()?.canCreatePr}
              hint={git.info()?.canCreatePr ? undefined : t("git.menu.prUnavailable")}
              onSelect={() => void git.createPr()} />
          </If>
          <If when={offersPublish()}>
            <MenuItem testID={id("action-publish")} icon="push" label={t("repository.publish")}
              disabled={git.busy()} onSelect={openPublish} />
          </If>
          <If when={notice()}>
            {(text) => <MenuNote text={text()} tone="warning" testID={id("action-notice")} />}
          </If>
          <If when={git.output()}>
            <MenuSeparator />
            <MenuItem testID={id("push-output")} label={t("git.action.output")} onSelect={() => pushOutputOpen.set(true)} />
          </If>
        </SplitRow>
      </View>
      <CommitDialog git={git} />
      <PushOutputDialog git={git} open={pushOutputOpen()} onOpenChange={(next) => pushOutputOpen.set(next)} />
    </If>
  );
  return (
    <>
      <If when={initTarget()}>
        <DetailRow icon={quick().icon} testID={id("action-initialize")}
          label={initializeGit.busy() ? t("git.action.initializing") : quick().label()}
          onPress={initializeGit.busy() ? undefined : () => {
            const current = initTarget();
            if (current) void initializeGit(current);
          }} />
      </If>
      {repositoryActions}
      <PublishRepositoryDialog target={activePublish()} canPublish={() => Boolean(activePublish() && git.info()?.canPublish)}
        onClose={() => publishTarget.set(null)} onChange={(changed) => {
          const target = publishTarget();
          if (target === changed) refreshGitState(target.thread);
        }} />
    </>
  );
}
