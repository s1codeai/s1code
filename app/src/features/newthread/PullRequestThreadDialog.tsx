import { computed, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { corner } from "../../ui/control";
import { preparingRepair } from "../forge/handoff";
import { checkoutFailure } from "./checkoutFailure";
import { Spinner } from "../../ui/motion";
import { startNewThreadFromPullRequest } from "../../store/selection";
import { isOnline, isScratch } from "../../store/session";
import { preparePullRequestThread, pullRequestReference, resolvePullRequest } from "../../store/threads";
import type { ProjectView, PullRequestCheckoutMode, ResolvedPullRequestView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { isNarrow } from "../../ui/layout";
import { errorStatus, StatusLine } from "../../ui/Status";
import { TextField } from "../../ui/TextField";
import { LineMark, Txt } from "../../ui/Txt";
import { Skeleton, SkeletonBar, SkeletonIcon } from "../../ui/Skeleton";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";

type Intent = { project: ProjectView; reference: string; mode?: PullRequestCheckoutMode; known?: ResolvedPullRequestView };
const target = signal<Intent | null>(null);

export function canOpenPullRequestThread(project: ProjectView | undefined): project is ProjectView {
  return project !== undefined && isOnline(project.envId) && !isScratch(project);
}

export function openPullRequestThread(project: ProjectView, reference = "", mode?: PullRequestCheckoutMode, known?: ResolvedPullRequestView) {
  if (canOpenPullRequestThread(project)) target.set({ project, reference, mode, known });
}

const previewFrame = `min-h-13 min-w-0 flex-row items-start gap-2.5 bg-surface-2 px-2.5 py-2 ${corner.box}`;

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
  const defaultMode = () => props.intent.mode ?? "worktree";
  const resolution = resource(() => isOnline(project().envId) ? settled() : null,
    (value) => resolvePullRequest(project(), value));
  const matches = () => parsed() !== null && parsed() === settled() && !resolution.loading();
  const known = () => props.intent.known && parsed() === pullRequestReference(props.intent.reference) ? props.intent.known : null;
  const pull = () => matches() ? resolution()?.pullRequest : known();
  const ready = () => isOnline(project().envId) && pull() != null && !modeInProgress();
  const choose = task(async (mode: PullRequestCheckoutMode) => {
    const value = parsed();
    if (!ready() || !value) return;
    error.set(null);
    modeInProgress.set(mode);
    try {
      const result = await preparePullRequestThread(project(), value, mode);
      if (!result.checkout) {
        error.set(checkoutFailure(result));
        return;
      }
      startNewThreadFromPullRequest(project(), result.checkout);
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
      return checkoutFailure(result ?? {});
    }
    if (touched() && !parsed()) return t("prThread.invalid");
    return null;
  };
  return (
    <Dialog open title={t("prThread.title")} dismissLabel={t("common.cancel")} busy={choose.busy()} testID="pr-thread-dialog"
      onOpenChange={(open) => { if (!open) target.set(null); }}
      onSubmit={() => void choose(defaultMode())}
      onAlternate={props.intent.mode ? undefined : () => void choose("local")}
      actions={
        <>
          <If when={!props.intent.mode}>
            <Button variant="outline" label={t("prThread.local")} testID="pr-thread-local" keys="mod+shift+enter" disabled={!ready()}
              busy={modeInProgress() === "local"} onPress={() => void choose("local")} />
          </If>
          <Button label={defaultMode() === "local" ? t("prThread.local") : t("prThread.worktree")} labels={[t("prThread.local"), t("prThread.worktree")]} variant="solid"
            testID={`pr-thread-${defaultMode()}`} keys="enter" disabled={!ready()}
            busy={modeInProgress() === defaultMode()} onPress={() => void choose(defaultMode())} />
        </>
      }>
      <View class="min-w-0 gap-1">
        <View class="min-w-0 flex-row">
          <TextField value={reference()} label={t("prThread.field")} width="full" autoFocus submitOnly
            onEdit={(value) => { reference.set(value); touched.set(false); error.set(null); }}
            placeholder={t("prThread.placeholder")} disabled={choose.busy()} testID="pr-thread-reference" onCommit={() => {
              if (ready()) void choose(defaultMode());
              else { debounce.cancel(); settled.set(parsed()); touched.set(true); }
            }} />
        </View>
        <StatusLine reserve status={errorStatus(message(), { testID: "pr-thread-error" })} multiline={isNarrow()} />
      </View>
      <If when={parsed() && !matches() && !pull() && isOnline(project().envId)}>
        <View class={previewFrame}>
          <Skeleton class="min-w-0 flex-1 flex-row items-start gap-2.5" label={t("prThread.resolving")} testID="pr-thread-resolving">
            <LineMark><SkeletonIcon /></LineMark>
            <View class="min-w-0 flex-1 gap-2.5 pt-1.5"><SkeletonBar class="h-2.5 w-3/4" /><SkeletonBar class="h-2 w-2/5" /></View>
          </Skeleton>
        </View>
      </If>
      <If when={pull()}>
        {(pr) => (
          <View class={previewFrame} testID="pr-thread-preview">
            <LineMark><Icon name={pullRequestIcon(pr())} size={16} tone={pullRequestTone({ state: pr().state, isDraft: false })} /></LineMark>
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
    </Dialog>
  );
}

export function PullRequestThreadHost() {
  return <>
    <If when={target()}>{(intent) => <CheckoutDialog intent={intent()} />}</If>
    <If when={preparingRepair()}>{(intent) =>
      <Dialog open title={intent().failure ? t("review.prepareFailed") : t("review.preparing")}
        dismissLabel={intent().failure ? t("common.close") : t("common.cancel")} meta={<If when={!intent().failure}><Spinner tone="3" /></If>}
        status={intent().failure ? <StatusLine status={errorStatus(intent().failure, { testID: "pr-preparing-failure" })} multiline /> : undefined}
        sticky={!intent().failure} testID="pr-preparing" onOpenChange={(open) => { if (!open) preparingRepair.set(null); }}>
        <Txt tone="2" lines={2}>{intent().panel.title}</Txt>
        <Txt size="small" tone="3">{intent().panel.headBranch}</Txt>
      </Dialog>}
    </If>
  </>;
}
