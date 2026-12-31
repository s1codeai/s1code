import { View } from "nsh";
import { t } from "nsh/i18n";
import { openSideChat } from "../../shared/panes";
import { threadOf } from "../../store/session";
import type { ChatOutcomeView, ItemView } from "../../store/types";
import { Markdown } from "../../ui/Markdown";
import { Pressable } from "../../ui/Pressable";
import { ResultContext } from "../../ui/Result";
import { Txt } from "../../ui/Txt";
import { delegationStatus, outcomeTitle } from "./describe";
import { threadImageResolver } from "./images";
import { openLink } from "./open";
import { ThreadScopeContext } from "./scope";
import { SubagentMenu } from "./SubagentMenu";
import { DetailFrame, ToolResult } from "./ToolDetail";
import { webLinks } from "./WebLinks";

function ResultText(props: { text: string; threadId?: string }) {
  const scope = ThreadScopeContext();
  const host = ResultContext();
  return (
    <Markdown testID="delegated-result-text" size="small" text={props.text} hostLinks={webLinks(scope.selection(), "small")}
      onLinkPress={(url, modifiers) => openLink(url, modifiers, scope.thread(), host)}
      resolveImage={threadImageResolver(scope.envId(), props.threadId ?? scope.threadId())} />
  );
}

function DelegatedResult(props: { outcome: ChatOutcomeView }) {
  const scope = ThreadScopeContext();
  const child = () => threadOf(props.outcome.threadId, scope.envId() ?? undefined);
  const title = () => outcomeTitle(props.outcome, scope.envId() ?? undefined);
  const status = () => props.outcome.status ? delegationStatus(props.outcome.status) : undefined;
  const text = () => props.outcome.text || child()?.delegationResult?.preview || "";
  return (
    <DetailFrame padded testID="delegated-result">
      <View class="min-w-0 flex-row items-center gap-2">
        <If when={child()} else={<Txt size="small" weight="medium" tone="2" lines={1} shrink>{title()}</Txt>}>
          {(thread) => (
            <SubagentMenu class="min-w-0 shrink" thread={thread()} result={text} trigger={
              <Pressable shape="reference" label={title()} testID="delegated-result-open" onPress={() => openSideChat(thread().threadId, thread().envId)}>
                <Txt size="small" weight="medium" tone="reference" lines={1} shrink>{title()}</Txt>
              </Pressable>
            } />
          )}
        </If>
        <If when={props.outcome.status === "completed" ? undefined : status()}>
          {(shown) => <Txt size="small" tone={shown().tone} lines={1}>{shown().text}</Txt>}
        </If>
      </View>
      <If when={text()} else={<Txt size="small" tone="4">{t("step.noResultText")}</Txt>}>
        <ToolResult testID="delegated-result" title={title()} format="text" text={text}>
          {() => <ResultText text={text()} threadId={props.outcome.threadId} />}
        </ToolResult>
      </If>
    </DetailFrame>
  );
}

export function DelegatedResults(props: { value: ItemView }) {
  return (
    <If when={props.value.wokenBy.length > 0} else={<DetailFrame padded testID="delegated-result"><ResultText text={props.value.text} /></DetailFrame>}>
      <Each of={props.value.wokenBy} key="index">{(outcome) => <DelegatedResult outcome={outcome()} />}</Each>
    </If>
  );
}
