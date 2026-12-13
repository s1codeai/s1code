import { resource, View } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { issueComment, issueSetReaction, issueUpdate, loadIssueCandidates, loadIssueTimeline } from "../../store/forge";
import type { ForgeTargetView, IssueUpdateView } from "../../store/types";
import { Button } from "../../ui/Button";
import { forgeWritable, reviewWrite } from "./writes";
import { issueDraft, setIssueDraft } from "./reviewDrafts";
import { ReviewInput } from "./ReviewFields";

export function useIssueWrites(target: () => ForgeTargetView | undefined, readKey: () => string | null, allow: () => boolean, refresh: () => void) {
  const timeline = resource(() => {
    const value = target();
    const key = readKey();
    return value && key ? { target: value, key } : null;
  }, (input) => loadIssueTimeline(input.target));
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
      return { error: reply.error, values: reply.value?.labels.map((label) => ({ value: label.name })) ?? [] };
    },
    people: async (query: string) => {
      const value = target();
      if (!value) return { values: [] };
      const reply = await loadIssueCandidates(value, query);
      return { error: reply.error, values: reply.value?.people.map((person) => ({ value: person.login })) ?? [] };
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
  return <View class="shrink-0 flex-row items-end gap-2 px-4 pb-3 pt-1" testID="issue-comment-composer">
    <View class="min-w-0 flex-1">
      <ReviewInput label={t("review.leaveComment")} value={body()} testID="issue-comment-input"
        disabled={submit.busy()} onEdit={(text) => setIssueDraft(props.scope, text)} submit={() => void submit()} />
    </View>
    <Button size="small" variant="solid" label={t("review.postComment")} keys="mod+enter" busy={submit.busy()}
      disabled={submit.busy() || !body().trim()} testID="issue-comment-submit" onPress={() => void submit()} />
  </View>;
}
