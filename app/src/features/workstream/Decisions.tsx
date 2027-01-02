import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { toggled } from "../../lib/collections";
import { reportAsync } from "../../shared/feedback";
import { approvalsFor } from "../../store/session";
import type { ThreadView, WorkstreamBookView } from "../../store/types";
import { answerAsk, askCard, pickPostOption } from "../../store/workstreams";
import { Button } from "../../ui/Button";
import { errorStatus, StatusLine } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { approvalTitle } from "../composer/ApprovalDock";
import { plainMarkdown } from "../thread/preview";
import { askKey, asksInChat, optionRow, refusedAsk, replyToAsk, settleAsk } from "./asks";
import { PostFace } from "./PostFace";
import { toApproval, toAsk } from "./talk";

type Choice = { label: string; refused?: string; run: () => void };
export type Decision = { key: string; threadId: string; at: number; title: string; body?: string; choices: Choice[]; reply: { label: string; run: () => void } };

export function createDecisions(project: () => ThreadView, book: () => WorkstreamBookView) {
  const sent = signal<ReadonlySet<string>>(new Set());
  const answer = async (itemId: string, questionId: string, label: string) => {
    const ask = { envId: project().envId, threadId: project().threadId, itemId };
    const key = askKey(ask);
    sent.update((all) => toggled(all, key, true));
    if (!await settleAsk(ask, optionRow(label), () => answerAsk(ask, [{ questionId, values: [label] }]))) sent.update((all) => toggled(all, key, false));
  };
  const reply = (itemId: string) => ({
    label: t("feed.answer"),
    run: () => {
      toAsk(project(), itemId);
      if (asksInChat(project())) replyToAsk({ envId: project().envId, threadId: project().threadId, itemId });
    },
  });
  return computed<Decision[]>(() => {
    const { envId, threadId } = project();
    const asked = book().asks.map((post): Decision => ({
      key: post.postId, threadId: post.threadId, at: post.at, title: plainMarkdown(post.title), body: post.body ?? undefined,
      choices: post.options.map(({ label }, index) => ({ label, run: () => void reportAsync(pickPostOption(project(), post.postId, index)) })),
      reply: reply(askCard(post.postId)),
    }));
    const questions = book().questions.flatMap(({ threadId: from, at, item }): Decision[] => {
      const [question, ...others] = item.questions;
      const itemId = from === threadId ? item.itemId : askCard(item.itemId);
      const key = askKey({ envId, threadId, itemId });
      if (!question || sent().has(key)) return [];
      const plain = others.length === 0 && !question.multiSelect;
      return [{
        key, threadId: from, at, title: question.question,
        choices: plain ? question.options.map(({ label }) => ({ label, refused: refusedAsk(key, optionRow(label)), run: () => void answer(itemId, question.id, label) })) : [],
        reply: reply(itemId),
      }];
    });
    const approvals = approvalsFor(threadId, envId).map((approval): Decision => ({
      key: approval.requestId, threadId: approval.threadId, at: approval.createdAt, title: approvalTitle(approval), choices: [],
      reply: { label: t("feed.review"), run: () => toApproval(approval) },
    }));
    return [...asked, ...questions, ...approvals].sort((a, b) => a.at - b.at);
  });
}

export function DecisionRow(props: { project: ThreadView; decision: Decision }) {
  const choices = () => props.decision.choices;
  const refused = () => errorStatus(choices().find((choice) => choice.refused)?.refused);
  return (
    <View class="w-full flex-row gap-3 border-b border-line-1 px-4 py-3.5" testID={`feed-ask-${props.decision.key}`}>
      <PostFace project={props.project} post={{ postId: props.decision.key, threadId: props.decision.threadId }} />
      <View class="min-w-0 flex-1">
        <Txt size="step" weight="semibold">{props.decision.title}</Txt>
        <If when={props.decision.body}>{(body) => <Txt size="step" tone="2">{plainMarkdown(body())}</Txt>}</If>
        <View class="flex-row flex-wrap gap-2 pt-2.5">
          <Each of={choices()} key={(choice) => choice.label}>
            {(choice, index) => <Button round cut variant={index() === 0 ? "solid" : "soft"} label={choice().label} testID={`feed-ask-option-${index()}`} onPress={choice().run} />}
          </Each>
          <If when={choices().length === 0}><Button round variant="solid" label={props.decision.reply.label} testID="feed-ask-reply" onPress={props.decision.reply.run} /></If>
        </View>
        <If when={refused()}>{(status) => <View class="pt-1.5"><StatusLine status={status()} multiline /></View>}</If>
      </View>
    </View>
  );
}
