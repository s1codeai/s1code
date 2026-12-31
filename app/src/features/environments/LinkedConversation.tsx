import { resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { joinDots } from "../../i18n/format";
import { watch } from "../../lib/reactive";
import { environmentName } from "../../shared/names";
import { earlierLinkedThread, onLinkedThread, peerLinks } from "../../store/environments";
import { environmentOf, hasPermission } from "../../store/session";
import type { ItemView, LinkedThreadView, ThreadStatus } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Markdown } from "../../ui/Markdown";
import { Pressable } from "../../ui/Pressable";
import { errorStatus, StatusLine } from "../../ui/Status";
import { panel } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { ChatSkeleton } from "../thread/ChatSkeleton";
import { MoveDivider } from "../thread/MoveDivider";
import { describeItem } from "../thread/describe";
import { addRequest } from "./actions";
import { problems } from "./LinkedMachines";
import { linkedTarget, type LinkedTarget, useLinkedConnection } from "./linkedView";

const states: Record<ThreadStatus, () => string> = {
  idle: () => t("peer.idle"),
  running: () => t("delegation.running"),
  waitingApproval: () => t("delegation.waiting"),
  completed: () => t("delegation.completed"),
  cancelled: () => t("delegation.stopped"),
  failed: () => t("delegation.failed"),
  interrupted: () => t("delegation.interrupted"),
};

function Entry(props: { item: ItemView }) {
  const user = () => props.item.kind === "userMsg" && !props.item.wake;
  const body = () => props.item.text || props.item.preview || props.item.conclusion;
  const text = () => {
    const item = props.item;
    if (item.kind === "question") return item.questions.map((part) => part.question).join("\n");
    if (item.kind === "plan") return item.entries.map((line) => line.content).join("\n");
    if (item.kind === "handoffRequest") return item.handoffRequest?.label;
    if (item.kind === "linkRequest") return item.linkRequest?.reason;
    if (item.kind === "htmlRender") return item.htmlRender?.title;
    return body();
  };
  const header = () => {
    if (user()) return t("peer.user");
    if (props.item.kind === "agentMsg" || props.item.kind === "sentMessage") return t("peer.agent");
    if (props.item.kind === "handoffRequest") return t("move.request");
    const step = describeItem(props.item, undefined);
    return [step.verb, step.who, step.object, step.trailer].filter(Boolean).join(" ");
  };
  const fold = () => props.item.kind === "execCommand" || props.item.kind === "thought" || props.item.kind === "generic";
  const expanded = signal(false);
  const note = () => text() || props.item.attachments.map((asset) => asset.name).join(", ");
  return (
    <View class="min-w-0 gap-1.5" classList={{ [`px-3 py-2 ${panel}`]: user() }} testID={`linked-item-${props.item.itemId}`}>
      <If when={fold() && note()} else={<Txt size="small" weight="medium" tone="3">{header()}</Txt>}>
        <Pressable shape="line" label={header()} expanded={expanded()} onPress={() => expanded.set(!expanded())}>
          <Txt size="small" tone="3" lines={2} shrink>{expanded() ? "▾" : "▸"} {header()}</Txt>
        </Pressable>
      </If>
      <If when={!fold() || expanded()}>
        <If when={props.item.kind === "agentMsg" || props.item.kind === "sentMessage"} else={<Txt tone="2">{note()}</Txt>}>
          <Markdown text={note()} streaming={props.item.status === "running"} testID={`linked-answer-${props.item.itemId}`} />
        </If>
      </If>
    </View>
  );
}

function LinkedConversation(props: { target: LinkedTarget }) {
  const page = signal<LinkedThreadView | null>(null);
  const loading = signal(false);
  const revision = signal(0);
  const source = () => environmentOf(props.target.source);
  const online = () => source()?.connection === "online";
  const mayAdd = () => online() && hasPermission(props.target.source, "accessWrite") && !environmentOf(props.target.envId);
  const links = resource(() => mayAdd() && ({ source: props.target.source, revision: revision() }), (input) => peerLinks(input.source));
  const link = () => links()?.links.find(item => item.envId === props.target.envId);
  const connection = useLinkedConnection(() => props.target, link);
  const manual = () => !link()?.canPair || !!connection.problem();
  watch(() => ({ connected: online(), revision: revision(), target: props.target }), ({ connected, target }) => {
    page.set(null);
    loading.set(false);
    if (!connected) return;
    return onLinkedThread(target.source, target.envId, target.threadId, (value) => {
      page.set(value);
      loading.set(false);
    });
  });
  const error = () => !online() ? "offline" : page()?.error;
  const more = () => {
    const cursor = page()?.key;
    if (cursor && earlierLinkedThread(cursor)) loading.set(true);
  };
  const subtitle = () => {
    const loaded = page();
    const state = loaded?.status ? states[loaded.status]() : "";
    return joinDots([loaded?.label, state, t("peer.readThrough", { source: environmentName(source()) })]
      .filter((value): value is string => !!value));
  };
  return (
    <Dialog open={!addRequest()} size="wide" testID="linked-thread" title={page()?.title || t("peer.conversation")}
      meta={<Txt size="small" tone="3">{t("sharing.access.readOnly")}</Txt>}
      dismissLabel={t("common.close")} dismissTestID="linked-thread-close"
      onOpenChange={(open) => { if (!open) linkedTarget.set(null); }}
      status={connection.problem() ? <StatusLine status={errorStatus(connection.problem())} multiline /> : undefined}
      actions={<If when={!error() && mayAdd() && !links.loading()}>
        <Button variant="solid" testID={manual() ? "linked-thread-connect" : "linked-thread-add"}
          label={manual() ? t("move.connect") : t("peer.addHere")} labels={[t("move.connect"), t("peer.addHere")]} busy={connection.connect.busy()}
          disabled={connection.connect.busy()} onPress={() => void connection.connect(manual())} />
      </If>}>
      <If when={error()} else={
        <If when={page()} else={<View class="h-90"><ChatSkeleton class="h-full" testID="linked-thread-loading" /></View>}>
          {(loaded) => (
            <View class="min-h-90 gap-3">
              <Txt size="small" tone="3">{subtitle()}</Txt>
              <If when={loaded().earlier}>
                <Button label={t("thread.loadEarlier")} disabled={loading()} busy={loading()} testID="linked-thread-more" onPress={more} />
              </If>
              <Each of={loaded().items} key={(item) => item.itemId}>
                {(item) => <If when={item().movedFrom} else={<Entry item={item()} />}>{(from) => <MoveDivider from={from()} />}</If>}
              </Each>
            </View>
          )}
        </If>
      }>
        {(problem) => (
          <View class="gap-2">
            <StatusLine status={errorStatus(problems[problem()]())} multiline />
            <Button label={t("remote.retry")} onPress={() => revision.update((n) => n + 1)} disabled={!online()} />
          </View>
        )}
      </If>
    </Dialog>
  );
}

export function LinkedThreadHost() {
  return <If when={linkedTarget()}>{(target) => <LinkedConversation target={target()} />}</If>;
}
