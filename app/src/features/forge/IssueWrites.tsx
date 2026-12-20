import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { snapshotResource } from "../../lib/snapshot";
import { task } from "../../lib/reactive";
import { issueComment, issueSetReaction, issueUpdate, loadIssueCandidates, loadIssueTimeline, recentTimeline } from "../../store/forge";
import type { ForgeTargetView, IssueUpdateView } from "../../store/types";
import { Kbd } from "../../ui/Kbd";
import { IconButton } from "../../ui/IconButton";
import { Txt } from "../../ui/Txt";
import { Spinner } from "../../ui/motion";
import { forgeWritable, reviewWrite } from "./writes";
import { issueDraft, setIssueDraft } from "./reviewDrafts";
import { labelCandidate, ReviewInput } from "./ReviewFields";
import { fieldFocus } from "../../ui/styles";

export function useIssueWrites(target: () => ForgeTargetView | undefined, readKey: () => string | null, allow: () => boolean, refresh: () => void) {
  const timeline = snapshotResource(computed(() => target() ? readKey() : null), recentTimeline, (key) => {
    const value = target();
    if (!value) throw new Error("Missing issue target");
    return loadIssueTimeline(value, key);
  });
  const allowed = () => {
    const value = target();
    return Boolean(value && readKey() && allow() && forgeWritable(value.envId));
  };
  const write = async (run: (target: ForgeTargetView) => ReturnType<typeof issueUpdate>) => {
    const value = target();
    if (!value || !allowed()) return false;
    const ok = await reviewWrite(() => run(value));
    if (ok) refresh();
    return ok;
  };
  return {
    allowed,
    timeline,
    update: (change: IssueUpdateView) => write((value) => issueUpdate(value, change)),
    comment: (body: string) => write((value) => issueComment(value, { body })),
    react: (change: Parameters<typeof issueSetReaction>[1]) => write((value) => issueSetReaction(value, change)),
    labels: async (query: string) => {
      const value = target();
      if (!value) return { values: [] };
      const reply = await loadIssueCandidates(value, query);
      return { error: reply.error, values: reply.value?.labels.map(labelCandidate) ?? [] };
    },
    people: async (query: string) => {
      const value = target();
      if (!value) return { values: [] };
      const reply = await loadIssueCandidates(value, query);
      return { error: reply.error, values: reply.value?.people.map((person) => ({ value: person.login, detail: person.name ?? undefined })) ?? [] };
    },
  };
}

export type IssueWrites = ReturnType<typeof useIssueWrites>;

export function IssueComposer(props: { scope: string; writes: IssueWrites }) {
  const body = () => issueDraft(props.scope);
  const submit = task(async () => {
    const key = props.scope;
    const original = body();
    if (!original.trim() || !await props.writes.comment(original.trim())) return;
    if (issueDraft(key) === original) setIssueDraft(key, "");
  });
  return <View class="shrink-0 px-4 pb-3 pt-1" testID="issue-comment-composer">
    <View class={`min-w-0 gap-1 rounded-(--radius-box) border border-line-2 bg-raised p-1.5 ${fieldFocus}`}>
      <ReviewInput label={t("review.leaveComment")} value={body()} testID="issue-comment-input" bare
        disabled={submit.busy()} onEdit={(text) => setIssueDraft(props.scope, text)} submit={() => void submit()} />
      <View class="flex-row items-center justify-end gap-1">
        <If when={submit.busy()} else={<Kbd keys="mod+enter" />}>
          <Spinner /><Txt size="small" tone="3">{t("forge.postingIssue")}</Txt>
        </If>
        <IconButton variant="solid" size={24} icon="arrow-up" label={submit.busy() ? t("forge.postingIssue") : t("review.postComment")}
          disabled={submit.busy() || !body().trim()} testID="issue-comment-submit" onPress={() => void submit()} />
      </View>
    </View>
  </View>;
}
