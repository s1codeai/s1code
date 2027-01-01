import { computed, View, type ViewRef } from "nsh";
import { LOCAL, rootOf } from "../../store/session";
import { Markdown, type MarkdownTag } from "../../ui/Markdown";
import { Mention, type MentionKind } from "../../ui/Mention";
import type { MessageReferences } from "../../ui/MessageText";
import { codeReference, createLinkTagger, fileTarget, LINK_TAG, linkReference, threadTarget } from "./links";
import { Footer, turnHover } from "./Footer";
import { threadImageResolver } from "./images";
import { webLinks } from "./WebLinks";
import { failureSlot, FailureMark } from "../../ui/failure";
import { ScrollChain } from "../../ui/RenderFrame";
import { ResultContext } from "../../ui/Result";
import { LinkMenu } from "../forge/LinkItems";
import { FileMenu } from "../workbench/FileItems";
import { openLink } from "./open";
import { safeDecode } from "./paths";
import { ChatHostContext } from "./host";
import { fileHint, forgeReference, threadHint } from "./references";
import { QuotableText } from "./QuotableText";
import { rowText } from "./reading";
import type { TurnFooter } from "./rows";
import { scopedTestId, ThreadScopeContext, type ThreadScope } from "./scope";

const ABOVE = 36;

export function LinkReference(props: { node: MarkdownTag; root: string | undefined; envId: string; size?: "body" | "small" }) {
  const scope = ThreadScopeContext();
  const host = ResultContext();
  const chatHost = ChatHostContext();
  const failure = failureSlot();
  const url = () => safeDecode(props.node.attributes?.href ?? "");
  const label = () => props.node.text ?? "";
  const thread = () => threadTarget(url(), props.envId);
  const forge = () => (thread() ? undefined : forgeReference(url(), scope.thread()));
  const file = () => (thread() || forge() ? null : fileTarget(url(), props.root));
  const kind = (): MentionKind => {
    if (thread()) return "thread";
    return forge()?.kind ?? "file";
  };
  const openedChat = () => {
    const target = thread();
    return !!target && chatHost.openChat(scope.thread(), target);
  };
  const hint = () => {
    const target = thread();
    if (target) return threadHint(target, label());
    const reference = forge();
    if (reference) return reference.hint;
    const path = file();
    return path ? fileHint(path.path, path.line) : undefined;
  };
  const mention = () => (
    <Mention
      kind={kind()}
      state={forge()?.state}
      label={label()}
      place="message"
      size={props.size}
      copyText={forge() ? url() : label()}
      hint={hint()}
      onPress={(event) => { if (!openedChat()) openLink(url(), event?.modifiers, scope.thread(), host); }}
    >
      <FailureMark slot={failure} />
    </Mention>
  );
  const open = () => openLink(url(), undefined, scope.thread(), host);
  return (
    <If when={forge()} else={
      <If when={file()} else={mention()}>
        {(target) => <FileMenu subject={{ kind: "workspace", envId: props.envId, threadId: scope.threadId(), ...target() }} trigger={mention()} failure={failure} open={open} />}
      </If>
    }>
      {(thing) => <LinkMenu thing={thing()} thread={scope.thread()} trigger={mention()} open={open} />}
    </If>
  );
}

export function messageReferences(scope: ThreadScope): MessageReferences {
  const root = () => rootOf(scope.thread());
  return {
    link: (url, text) => linkReference(url, text, root()),
    code: (code) => codeReference(code, root()),
    render: (node) => <LinkReference node={node} root={root()} envId={scope.thread()?.envId ?? LOCAL} />,
  };
}

export function AgentText(props: { itemId: string; footer?: TurnFooter; size?: "body" | "step"; finish?: (text: string) => string; bound: () => boolean }) {
  const scope = ThreadScopeContext();
  const host = ResultContext();
  const value = () => scope.item(props.itemId);
  const text = rowText(props.bound, () => value()?.text);
  const root = computed(() => rootOf(scope.thread()));
  const streaming = computed(() => value()?.status === "running");
  const shown = () => (props.finish && !streaming() ? props.finish(text()) : text());
  const tagInternalLinks = createLinkTagger();
  const scroll = ScrollChain();
  const reveal = async (view: ViewRef) => {
    const [spot, pane] = await Promise.all([view.measure(), scope.viewport()?.measure()]);
    if (spot && pane) scroll?.(spot.pagePosition.y - pane.pagePosition.y - ABOVE);
  };
  return (
    <View testID={scopedTestId(scope, "answer-row")} class="w-full gap-1" {...turnHover(scope, () => value()?.turnId)}>
      <View testID={scopedTestId(scope, `answer-${props.itemId}`)} class="w-full">
        <QuotableText>
          <Markdown
            windowed
            size={props.size}
            text={shown()}
            transformText={(text) => tagInternalLinks(text, root(), streaming())}
            streaming={streaming()}
            hostLinks={webLinks(scope.selection())}
            onLinkPress={(url, modifiers) => openLink(url, modifiers, scope.thread(), host)}
            onReveal={(view) => void reveal(view)}
            tags={[LINK_TAG]}
            resolveImage={threadImageResolver(scope.envId(), props.bound() ? scope.threadId() : null, undefined, props.itemId)}
            renderTag={(node) => <LinkReference node={node} root={root()} envId={scope.thread()?.envId ?? LOCAL} />}
          />
        </QuotableText>
      </View>
      <If when={props.footer}>
        {(footer) => <Footer itemId={footer().itemId} endedAt={footer().endedAt} />}
      </If>
    </View>
  );
}
