import { computed, View } from "nsh";
import { LOCAL, rootOf } from "../../store/session";
import { Markdown, type MarkdownTag } from "../../ui/Markdown";
import { Mention, type MentionKind } from "../../ui/Mention";
import { createLinkTagger, fileTarget, LINK_TAG, threadTarget } from "./links";
import { Footer, turnHover } from "./Footer";
import { threadImageResolver } from "./images";
import { remoteLinks } from "./WebLinks";
import { openLink } from "./open";
import { safeDecode } from "./paths";
import { fileHint, forgeReference, threadHint } from "./references";
import { QuotableText } from "./QuotableText";
import { rowText } from "./reading";
import type { TurnFooter } from "./rows";
import { scopedTestId, ThreadScopeContext } from "./scope";

export function LinkReference(props: { node: MarkdownTag; root: string | undefined; envId: string; size?: "body" | "small" }) {
  const scope = ThreadScopeContext();
  const url = () => safeDecode(props.node.attributes?.href ?? "");
  const label = () => props.node.text ?? "";
  const thread = () => threadTarget(url(), props.envId);
  const forge = () => (thread() ? undefined : forgeReference(url(), scope.thread()));
  const file = () => (thread() || forge() ? null : fileTarget(url(), props.root));
  const kind = (): MentionKind => {
    if (thread()) return "thread";
    return forge()?.kind ?? "file";
  };
  const hint = () => {
    const target = thread();
    if (target) return threadHint(target, label());
    const reference = forge();
    if (reference) return reference.hint;
    const path = file();
    return path ? fileHint(path.path, path.line) : undefined;
  };
  return (
    <Mention
      kind={kind()}
      state={forge()?.state}
      label={label()}
      place="message"
      size={props.size}
      copyText={forge() ? url() : label()}
      hint={hint()}
      onPress={(event) => openLink(url(), event?.modifiers, scope.thread())}
    />
  );
}

export function AgentText(props: { itemId: string; footer?: TurnFooter; bound: () => boolean }) {
  const scope = ThreadScopeContext();
  const value = () => scope.item(props.itemId);
  const text = rowText(props.bound, () => value()?.text);
  const root = computed(() => rootOf(scope.thread()));
  const streaming = computed(() => value()?.status === "running");
  const tagInternalLinks = createLinkTagger();
  return (
    <View testID={scopedTestId(scope, "answer-row")} class="w-full gap-1" {...turnHover(scope, () => value()?.turnId)}>
      <View testID={scopedTestId(scope, `answer-${props.itemId}`)} class="w-full">
        <QuotableText>
          <Markdown
            windowed
            text={text()}
            transformText={(text) => tagInternalLinks(text, root(), streaming())}
            streaming={streaming()}
            hostLinks={remoteLinks(scope.selection())}
            onLinkPress={(url, modifiers) => openLink(url, modifiers, scope.thread())}
            tags={[LINK_TAG]}
            diagrams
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
