import { computed, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { nothingSaved, snapshotResource } from "../../lib/snapshot";
import { openPullRequest } from "../../shared/panes";
import { openThread } from "../../store/selection";
import { allThreads, isOnline } from "../../store/session";
import { loadPullRequestStack, rebasePullRequestStack } from "../../store/threads";
import type {
  PullRequestPanelStackView, PullRequestStackLayerView, PullRequestView, StackPinView,
  StackRebaseError, StackRebaseResult, ThreadView,
} from "../../store/types";
import { Button } from "../../ui/Button";
import { Txt } from "../../ui/Txt";
import { LinkItems, pullThing } from "../forge/LinkItems";
import { pullRequestUrl } from "../forge/targets";
import { prState } from "../thread/PullRequests";
import { LinkRow, PullRequestRest, pullRequestLook, type PullRequestMarks } from "./LinkRow";

export function usePullRequestStack(props: { thread: ThreadView; pr: PullRequestView }) {
  const scope = computed(() => JSON.stringify([props.thread.envId, props.thread.threadId, props.pr.url]));
  const source = computed(() => JSON.stringify([
    scope(), props.pr.state, props.pr.isDraft, props.thread.pullRequests.map((link) => [link.url, link.state, link.isDraft]),
  ]));
  return snapshotResource(source, nothingSaved, () => loadPullRequestStack(props.thread, props.pr), { scope, online: () => isOnline(props.thread.envId) });
}

export function stackPin(stack: PullRequestPanelStackView | null | undefined, number: number, action: "merge" | "rebase"): StackPinView | undefined {
  if (stack?.kind !== "native" || !stack.fresh || !stack.base || stack.number == null) return;
  const index = stack.layers.findIndex((layer) => layer.number === number);
  if (index < 0 || stack.layers[index]?.state !== "open") return;
  if (action === "rebase" && index !== stack.layers.length - 1) return;
  const heads = [];
  for (const layer of stack.layers.slice(0, index + 1)) {
    if (layer.state === "merged") continue;
    if (layer.state !== "open" || !layer.headSha || (action === "merge" && (!layer.draftKnown || layer.isDraft))) return;
    heads.push({ number: layer.number, headSha: layer.headSha });
  }
  return { number: stack.number, base: stack.base, heads };
}

const rebaseError: Record<StackRebaseError, (result: StackRebaseResult) => string> = {
  changed: () => t("pr.stackChanged"),
  permission: () => t("pr.stackPermission"),
  conflict: (result) => t("pr.stackConflict", { number: result.number ?? 0, count: result.completed }),
  git: (result) => t("pr.stackGitError", { number: result.number ?? 0, count: result.completed }),
  failed: () => t("pr.actionFailed"),
};

export function StackRow(props: {
  layer: PullRequestStackLayerView; place: Pick<PullRequestView, "host" | "repository">; thread?: ThreadView; active: boolean; first: boolean; marks?: PullRequestMarks; open: () => void;
}) {
  const look = () => pullRequestLook(props.layer);
  const thing = () => pullThing({ url: pullRequestUrl(props.place, props.layer.number), number: props.layer.number });
  return (
    <LinkRow
      edge="content"
      testID={`pr-stack-layer-${props.layer.number}`}
      icon={look().icon}
      tone={look().tone}
      reference={`#${props.layer.number}`}
      title={props.layer.title ?? props.layer.headBranch}
      detail={[prState(props.layer), props.layer.headBranch].join(" · ")}
      rail={!props.first}
      current={props.active}
      rest={<PullRequestRest pr={{ ...props.layer, ...props.marks }} />}
      items={<LinkItems thing={thing()} thread={props.thread} open={props.active ? undefined : props.open} closed={props.layer.state !== "open"} />}
      menuID={`pr-stack-menu-${props.layer.number}`}
      onPress={props.open}
    />
  );
}

export function StackHead(props: { stack: PullRequestPanelStackView; action?: JSX.Element }) {
  return (
    <View class="h-8 flex-row items-center gap-1.5 pl-4 pr-2" testID="pr-stack-title">
      <If when={props.stack.kind === "derived"}>
        <Txt size="small" weight="medium" tone="3">{t("pr.stackDerived")}</Txt>
      </If>
      <Txt size="small" tone="3" lines={1} shrink>{t("pr.stackBase", { base: props.stack.base })}</Txt>
      <View class="flex-1" />
      {props.action}
    </View>
  );
}

const linkedMarks = (thread: ThreadView, pr: PullRequestView, number: number) => thread.pullRequests.find((link) =>
  link.number === number && link.host.toLowerCase() === pr.host.toLowerCase()
    && link.repository.toLowerCase() === pr.repository.toLowerCase());

export function openStackLayer(props: { thread: ThreadView; pr: PullRequestView; stack: PullRequestPanelStackView }, number: number) {
  const inRepository = (link: PullRequestView) => link.host.toLowerCase() === props.pr.host.toLowerCase()
    && link.repository.toLowerCase() === props.pr.repository.toLowerCase();
  const findLayer = (thread: ThreadView) => thread.pullRequests.find((link) => inRepository(link) && link.number === number);
  const linked = findLayer(props.thread);
  if (linked) {
    openPullRequest(props.thread, linked);
    return;
  }
  if (props.stack.kind === "native") {
    const anchor = props.thread.pullRequests.find((link) =>
      inRepository(link) && props.stack.layers.some((layer) => layer.number === link.number));
    if (anchor) {
      openPullRequest(props.thread, { number, url: pullRequestUrl(anchor, number) }, anchor.url);
    }
    return;
  }
  for (const thread of allThreads()) {
    if (thread.envId !== props.thread.envId) continue;
    const pr = findLayer(thread);
    if (!pr) continue;
    openThread(thread.threadId, thread.envId);
    openPullRequest(thread, pr);
    return;
  }
}

export function PullRequestStack(props: {
  thread: ThreadView;
  pr: PullRequestView;
  stack: PullRequestPanelStackView;
  writable: boolean;
  refresh: () => void;
  onBusy: (busy: boolean) => void;
}) {
  const confirmed = signal<string | null>(null);
  const outcome = signal<StackRebaseResult | null>(null);
  const pin = () => stackPin(props.stack, props.pr.number, "rebase");
  const version = computed(() => props.writable && pin() ? JSON.stringify(pin()) : null);
  watch(version, () => confirmed.set(null));
  const armed = () => version() != null && confirmed() === version();
  const run = task(async (request: StackPinView) => {
    props.onBusy(true);
    outcome.set(null);
    try {
      outcome.set(await rebasePullRequestStack(props.thread, props.pr, request));
    } catch {
      outcome.set({ completed: 0, error: "failed" });
    } finally {
      props.onBusy(false);
      props.refresh();
    }
  });
  function summary(result: StackRebaseResult) {
    return result.error ? rebaseError[result.error](result) : t("pr.stackRebased", { count: result.completed });
  }
  function rebase() {
    const request = pin();
    if (!request || !props.writable || run.busy()) return;
    if (!armed()) {
      confirmed.set(version());
      return;
    }
    confirmed.set(null);
    void run(request);
  }
  return (
    <View class="shrink-0" testID="pr-stack">
      <StackHead stack={props.stack} action={(
        <If when={pin() || run.busy()}>
          <Button testID="pr-stack-rebase" size="small" variant="outline"
            label={armed() ? t("pr.confirmStackRebase") : t("pr.rebaseStack")}
            labels={[t("pr.rebaseStack"), t("pr.confirmStackRebase")]}
            selected={armed()} disabled={!props.writable || run.busy()} busy={run.busy()} onPress={rebase} />
        </If>
      )} />
      <Each of={props.stack.layers} key={(layer) => layer.number}>
        {(layer) => <StackRow layer={layer()} place={props.pr} thread={props.thread} first={layer().number === props.stack.layers[0]?.number}
          active={layer().number === props.pr.number} marks={linkedMarks(props.thread, props.pr, layer().number)}
          open={() => openStackLayer(props, layer().number)} />}
      </Each>
      <If when={props.stack.kind === "native" && !props.stack.fresh}>
        <View class="px-3 pt-1"><Txt size="small" tone="3">{t("pr.stackStale")}</Txt></View>
      </If>
      <If when={outcome()}>
        {(result) => <View class="px-3 pt-1"><Txt size="small" tone={result().error ? "destructive" : "3"}>
          {summary(result())}
        </Txt></View>}
      </If>
    </View>
  );
}
