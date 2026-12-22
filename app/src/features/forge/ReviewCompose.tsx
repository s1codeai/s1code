import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { baseName } from "../thread/paths";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { Popover } from "../../ui/Popover";
import { Segmented } from "../../ui/Segmented";
import { Sheet } from "../../ui/Sheet";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import type { PullRequestReview, Verdict } from "./PullRequestReview";
import { CommentField } from "./CommentField";
import { ReviewInput } from "./ReviewFields";
import { updateReviewDraft } from "./reviewDrafts";

export function CommentBox(props: { review: PullRequestReview }) {
  const { review } = props;
  const text = () => review.draft().comment;
  return <If when={review.allowed()}>
    <CommentField testID="pr-comment" scope={review.scope()} value={text()} viewer={review.viewer()} avatarUrl={review.avatarOf(review.viewer())}
      offline={review.offline()} ready={text().trim().length > 0 && review.writable()} changesTo={review.commentState()}
      onEdit={(comment) => updateReviewDraft(review.scope(), (value) => ({ ...value, comment }))} send={(state) => void review.sendComment(state)} />
  </If>;
}

const verdictLabels: Record<Verdict, () => string> = {
  comment: () => t("review.comment"), approve: () => t("review.approve"), requestChanges: () => t("review.requestChanges"),
};
const verdicts = Object.keys(verdictLabels) as Verdict[];

function ReviewForm(props: { review: PullRequestReview; close: () => void }) {
  const { review } = props;
  const verdict = signal<Verdict>("comment");
  const draft = review.draft;
  const busy = () => review.sendReview.busy();
  const blocked = () => !review.writable() || busy() || review.staleDraft() || (verdict() !== "comment" && !review.canApprove())
    || (verdict() !== "approve" && !draft().summary.trim() && !draft().lines.length);
  const submit = () => { if (!blocked()) void review.sendReview(verdict(), false, props.close); };
  return (
    <View class="gap-2 p-2.5" testID="pr-review-popover">
      <ReviewInput label={t("review.summary")} value={draft().summary} testID="pr-review-input" disabled={busy()} autoFocus submit={submit}
        onEdit={(summary) => updateReviewDraft(review.scope(), (value) => ({ ...value, summary }))} />
      <Each of={draft().lines} key={(line) => line.id}>
        {(line) => <View class="group h-6 min-w-0 flex-row items-center gap-2 px-0.5" tooltip={<Tip label={[line().path, line().line].join(":")} detail={line().body} />}>
          <Txt size="small" tone="3" lines={1} shrink>{[baseName(line().path), line().line].join(":")}</Txt>
          <Txt size="small" tone="2" lines={1} grow>{line().body}</Txt>
          <IconButton size={20} iconSize={14} icon="close" label={t("review.removeDraft")} disabled={busy()} onPress={() => updateReviewDraft(review.scope(),
            (value) => ({ ...value, lines: value.lines.filter(({ id }) => id !== line().id) }))} />
        </View>}
      </Each>
      <If when={review.staleDraft()}><Txt tone="warning" size="small">{t("review.staleDraft")}</Txt></If>
      <If when={review.canApprove()}>
        <Segmented<Verdict> fill label={t("review.verdict")} value={verdict()} onChange={verdict.set}
          options={verdicts.map((value) => ({ value, label: verdictLabels[value](), testID: `pr-verdict-${value}` }))} />
      </If>
      <View class="flex-row justify-end">
        <Button size="small" variant="solid" label={busy() ? t("forge.submittingReview") : t("review.submitReview")}
          labels={[t("forge.submittingReview"), t("review.submitReview")]} keys="mod+enter" testID="pr-review-submit"
          busy={busy()} disabled={blocked()} onPress={submit} />
      </View>
    </View>
  );
}

export function ReviewSubmit(props: { review: PullRequestReview; trigger: "row" | "primary" }) {
  const open = signal(false);
  const primary = () => props.trigger === "primary";
  const label = () => primary() ? tn("pr.submitPending", props.review.draft().lines.length) : t("pr.review");
  const trigger = (press?: () => void) => <Button opensPopup size="small" variant={primary() ? "solid" : "ghost"} label={label()}
    testID={primary() ? "pr-finish-review" : "pr-review-open"} disabled={props.review.offline()} onPress={press} />;
  const form = () => <If when={open()}><ReviewForm review={props.review} close={() => open.set(false)} /></If>;
  return (
    <If when={isNarrow()} else={
      <Popover open={open()} trigger={trigger()} align="end" size="large" onOpenChange={open.set}>{form()}</Popover>
    }>
      {trigger(() => open.set(true))}
      <Sheet open={open()} label={label()} onOpenChange={open.set}>{form()}</Sheet>
    </If>
  );
}
