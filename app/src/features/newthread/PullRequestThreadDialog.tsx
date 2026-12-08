import { computed, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { failureText } from "../../shared/failures";
import { startNewThreadFromPullRequest } from "../../store/selection";
import { isOnline, isScratch, LOCAL } from "../../store/session";
import { preparePullRequestThread, pullRequestReference, resolvePullRequest } from "../../store/threads";
import type { ProjectView, PullRequestCheckoutMode, PullRequestThreadFailure } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog, DialogField } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { TextField } from "../../ui/TextField";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { prState, pullRequestTone } from "../thread/PullRequests";

type Intent = { project: ProjectView; reference: string };
const target = signal<Intent | null>(null);

export function canOpenPullRequestThread(project: ProjectView | undefined): project is ProjectView {
  return project?.envId === LOCAL && isOnline(project.envId) && !isScratch(project);
}

export function openPullRequestThread(project: ProjectView, reference = "") {
  if (canOpenPullRequestThread(project)) target.set({ project, reference });
}

const errors: Record<PullRequestThreadFailure, () => string> = {
  invalidReference: () => t("prThread.invalid"),
  wrongRepository: () => t("prThread.wrongRepository"),
  trackedChanges: () => t("prThread.trackedChanges"),
  branchInUse: () => t("prThread.branchInUse"),
  headUnavailable: () => t("prThread.headUnavailable"),
  missingTool: () => t("prThread.missingTool"),
  unauthenticated: () => t("prThread.unauthenticated"),
};

function CheckoutDialog(props: { intent: Intent }) {
  const reference = signal(props.intent.reference);
  const parsed = computed(() => pullRequestReference(reference()) ?? null);
  const settled = signal(parsed());
  const touched = signal(false);
  const error = signal<string | null>(null);
  const modeInProgress = signal<PullRequestCheckoutMode | null>(null);
  const debounce = pending();
  watch(parsed, (value) => {
    if (value !== settled()) debounce.after(450, () => settled.set(value));
    return debounce.cancel;
  });
  const project = () => props.intent.project;
  const resolution = resource(() => isOnline(project().envId) ? settled() : null,
    (value) => resolvePullRequest(project(), value));
  const matches = () => parsed() !== null && parsed() === settled() && !resolution.loading();
  const pull = () => matches() ? resolution()?.pullRequest : null;
  const ready = () => isOnline(project().envId) && pull() != null && !modeInProgress();
  const choose = task(async (mode: PullRequestCheckoutMode) => {
    const value = parsed();
    if (!ready() || !value) return;
    error.set(null);
    modeInProgress.set(mode);
    try {
      const result = await preparePullRequestThread(project(), value, mode);
      if (!result.checkout) {
        error.set(result.reason ? errors[result.reason]() : failureText(result.error));
        return;
      }
      startNewThreadFromPullRequest(project().projectId, result.checkout);
      if (!result.checkout.isOnPullRequestHead) showToast(() => t("prThread.offHead"));
      target.set(null);
    } catch {
      error.set(t("failure.generic"));
    } finally {
      modeInProgress.set(null);
    }
  });
  const message = () => {
    if (error()) return error();
    if (!isOnline(project().envId)) return t("failure.disconnected");
    if (matches() && resolution()?.error) {
      const result = resolution();
      return result?.reason ? errors[result.reason]() : failureText(result?.error);
    }
    if (touched() && !parsed()) return t("prThread.invalid");
    return null;
  };
  return (
    <Dialog open title={t("prThread.title")} description={t("prThread.description")} closeLabel={t("common.close")} testID="pr-thread-dialog"
      onOpen={() => {}} onOpenChange={(open) => { if (!open && !choose.busy()) target.set(null); }}
      actions={
        <>
          <Button variant="outline" label={t("common.cancel")} disabled={choose.busy()} onPress={() => target.set(null)} />
          <Button variant="outline" label={t("prThread.local")} testID="pr-thread-local" disabled={!ready()} busy={modeInProgress() === "local"}
            onPress={() => void choose("local")} />
          <Button label={t("prThread.worktree")} variant="solid" testID="pr-thread-worktree" disabled={!ready()}
            busy={modeInProgress() === "worktree"} onPress={() => void choose("worktree")} />
        </>
      }>
      <DialogField label={t("prThread.field")}>
        <TextField value={reference()} label={t("prThread.field")} width="full" autoFocus submitOnly
          onEdit={(value) => { reference.set(value); touched.set(false); error.set(null); }}
          placeholder={t("prThread.placeholder")} disabled={choose.busy()} testID="pr-thread-reference" onCommit={() => {
            if (ready()) void choose("worktree");
            else { debounce.cancel(); settled.set(parsed()); touched.set(true); }
          }} />
      </DialogField>
      <If when={pull()}>
        {(pr) => (
          <View class="min-w-0 flex-row items-start gap-2.5 rounded-xl border border-line-1 bg-surface-1 p-3" testID="pr-thread-preview">
            <Icon name="pull-request" size={16} tone={pullRequestTone({ state: pr().state, isDraft: false })} />
            <View class="min-w-0 flex-1 gap-0.5">
              <Txt lines={2} weight="medium">{t("prThread.preview", { number: pr().number, title: pr().title })}</Txt>
              <Txt lines={1} tone="3" size="small">
                {t("pr.branches", { head: pr().headBranch, base: pr().baseBranch })}
              </Txt>
            </View>
            <Txt size="small" tone="3">{prState({ state: pr().state, isDraft: false })}</Txt>
          </View>
        )}
      </If>
      <If when={parsed() && !matches()}><Txt size="small" tone="3">{t("prThread.resolving")}</Txt></If>
      <If when={message()}>{(error) => <Txt size="small" tone="destructive" testID="pr-thread-error">{error()}</Txt>}</If>
    </Dialog>
  );
}

export function PullRequestThreadHost() {
  return <If when={target()}>{(intent) => <CheckoutDialog intent={intent()} />}</If>;
}
