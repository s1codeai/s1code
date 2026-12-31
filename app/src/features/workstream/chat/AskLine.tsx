import { View } from "nsh";
import { t } from "nsh/i18n";
import { joinDots, joinParts } from "../../../i18n/format";
import type { AskOutcome, AskView, ItemView } from "../../../store/types";
import { Icon } from "../../../ui/Icon";
import type { IconName } from "../../../ui/icons";
import { focusRing, traceLine } from "../../../ui/styles";
import { Txt } from "../../../ui/Txt";
import { ApprovalDetails } from "../../composer/ApprovalDock";
import { approvalSubject } from "../../composer/approvalText";
import { answersOf, answerSummary } from "../../composer/questions";
import { isExpanded, toggleExpanded } from "../../thread/expanded";
import { itemKey } from "../../thread/rows";
import { scopedTestId, ThreadScopeContext } from "../../thread/scope";
import { Asker } from "./Asker";

const oneLine = (text: string) => text.replace(/\s+/g, " ").trim();

const given = (ask: AskView) => joinDots(answersOf(ask).map(({ text }) => oneLine(text)).filter(Boolean));

const ends: Record<AskOutcome, { icon: IconName; text: (ask: AskView) => string }> = {
  waiting: { icon: "check", text: () => "" },
  answered: { icon: "check", text: given },
  answeredByAgent: { icon: "check", text: (ask) => t("workstream.ask.byAgent", { answer: given(ask) }) },
  skipped: { icon: "close", text: () => t("workstream.ask.skipped") },
  allowedOnce: { icon: "check", text: () => t("workstream.ask.allowedOnce") },
  allowedSession: { icon: "check", text: () => t("workstream.ask.allowedSession") },
  denied: { icon: "close", text: () => t("workstream.ask.denied") },
  saved: { icon: "check", text: () => t("workstream.ask.saved") },
  declined: { icon: "close", text: () => t("secret.declined") },
  ended: { icon: "close", text: () => t("workstream.ask.ended") },
};

function subject(ask: AskView): string {
  if (ask.approval) return approvalSubject(ask.approval);
  return ask.secret?.label ?? ask.questions[0]?.question ?? "";
}

export function AskLine(props: { itemId: string; item: ItemView; ask: AskView; asker?: string }) {
  const scope = ThreadScopeContext();
  const end = () => ends[props.ask.outcome];
  const about = () => oneLine(subject(props.ask));
  const result = () => end().text(props.ask);
  const open = () => isExpanded(scope.threadId(), itemKey(props.itemId));
  return (
    <View class="w-full">
      <View role="button" focusable testID={scopedTestId(scope, "ask-line")} accessibilityLabel={joinParts([about(), result()])} accessibilityState={{ expanded: open() }}
        class={`group min-w-0 flex-row items-center gap-2 py-px ${traceLine} ${focusRing}`} onPress={() => toggleExpanded(scope.threadId(), itemKey(props.itemId))}>
        <Icon name={end().icon} size={14} tone="3" />
        <Txt size="step" tone="3" hoverTone="1" lines={1} shrink>{about()}</Txt>
        <View class="max-w-[60%] shrink-0"><Txt size="step" weight="medium" tone={end().icon === "check" ? "1" : "3"} lines={1}>{result()}</Txt></View>
      </View>
      <If when={open()}>
        <View class="w-full gap-1.5 pb-1 pl-5.5 pt-1" testID={scopedTestId(scope, "ask-details")}>
          <If when={props.asker}>{(threadId) => <Asker threadId={threadId()} />}</If>
          <If when={props.ask.approval}>{(approval) => <ApprovalDetails approval={approval()} />}</If>
          <If when={props.ask.note}>{(note) => <Txt size="small" tone="3">{note()}</Txt>}</If>
          <If when={props.ask.secret?.reason}>{(reason) => <Txt size="small" tone="3">{reason()}</Txt>}</If>
          <If when={props.ask.questions.length > 0}>
            <Txt size="small" tone="2">{answerSummary(props.ask) || props.ask.questions.map(({ question }) => question).join("\n\n")}</Txt>
          </If>
        </View>
      </If>
    </View>
  );
}
