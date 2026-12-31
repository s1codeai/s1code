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
import type { ProjectView, PullRequestCheckoutMode } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { isNarrow } from "../../ui/layout";
import { errorStatus, StatusLine } from "../../ui/Status";
import { TextField } from "../../ui/TextField";
import { LineMark, Txt } from "../../ui/Txt";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";

type Intent = { project: ProjectView; reference: string; mode?: PullRequestCheckoutMode };
const target = signal<Intent | null>(null);

export function canOpenPullRequestThread(project: ProjectView | undefined): project is ProjectView {
  return project !== undefined && isOnline(project.envId) && !isScratch(project);
}

export function openPullRequestThread(project: ProjectView, reference = "", mode?: PullRequestCheckoutMode) {
  if (canOpenPullRequestThread(project)) target.set({ project, reference, mode });
}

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
      meta={
        <If when={parsed() && !matches()}><Txt size="small" tone="3" lines={1}>{t("prThread.resolving")}</Txt></If>
      }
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
      <If when={pull()}>
        {(pr) => (
          <View class={`min-w-0 flex-row items-start gap-2.5 bg-surface-2 px-2.5 py-2 ${corner.box}`} testID="pr-thread-preview">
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
