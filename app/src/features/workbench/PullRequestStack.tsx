import { computed, resource, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { openPullRequest } from "../../shared/panes";
import { openThread } from "../../store/selection";
import { allThreads, isOnline } from "../../store/session";
import { loadPullRequestStack, rebasePullRequestStack } from "../../store/threads";
import type {
  PullRequestPanelStackView, PullRequestStackLayerView, PullRequestView, StackPinView,
  StackRebaseError, StackRebaseResult, ThreadView,
} from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { scrollbarTheme } from "../../ui/scrollbar";

export function usePullRequestStack(props: { thread: ThreadView; pr: PullRequestView }) {
  const source = computed(() => isOnline(props.thread.envId) ? JSON.stringify([
    props.thread.envId, props.thread.threadId, props.pr.url, props.pr.state, props.pr.isDraft,
    props.thread.pullRequests.map((link) => [link.url, link.state, link.isDraft]),
  ]) : null);
  return resource(source, () => loadPullRequestStack(props.thread, props.pr));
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

export function StackRow(props: { layer: PullRequestStackLayerView; active: boolean; open: () => void }) {
  const label = () => t("pr.stackLayer", {
    number: props.layer.number,
    title: props.layer.title ?? props.layer.headBranch,
  });
  return (
    <Pressable shape="row" label={label()} onPress={props.open} selected={props.active}
      testID={`pr-stack-layer-${props.layer.number}`}>
      <View class="min-h-7 min-w-0 flex-row items-center gap-2 px-2"
        style={{ marginLeft: Math.min(props.layer.depth, 4) * 10 }}>
        <Icon name={pullRequestIcon(props.layer)} size={14} tone={pullRequestTone(props.layer)} />
        <Txt grow shrink lines={1} size="small" weight={props.active ? "medium" : "normal"}>{label()}</Txt>
        <Txt size="small" tone="3">{prState(props.layer)}</Txt>
      </View>
    </Pressable>
  );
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
  function openLayer(number: number) {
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
        openPullRequest(props.thread, { number, url: `https://${anchor.host}/${anchor.repository}/pull/${number}` }, anchor.url);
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
  return (
    <View class="shrink-0 gap-1 border-b border-line-1 px-4 py-2" testID="pr-stack">
      <View class="min-w-0 flex-row flex-wrap items-center justify-between gap-1">
        <Txt size="small" weight="medium" testID="pr-stack-title">
          {props.stack.kind === "native" ? t("pr.nativeStack", { base: props.stack.base }) : t("pr.derivedStack", { base: props.stack.base })}
        </Txt>
        <If when={pin() || run.busy()}>
          <Button testID="pr-stack-rebase" label={armed() ? t("pr.confirmStackRebase") : t("pr.rebaseStack")}
            variant="outline" disabled={!props.writable || run.busy()} busy={run.busy()} onPress={rebase} />
        </If>
      </View>
      <Scroll scrollbar={scrollbarTheme} smoothWheel class="max-h-28" contentClass="gap-0.5">
        <Each of={props.stack.layers} key={(layer) => layer.number}>
          {(layer) => <StackRow layer={layer()} active={layer().number === props.pr.number} open={() => openLayer(layer().number)} />}
        </Each>
      </Scroll>
      <If when={props.stack.kind === "native" && !props.stack.fresh}>
        <Txt size="small" tone="3">{t("pr.stackStale")}</Txt>
      </If>
      <If when={outcome()}>
        {(result) => <Txt size="small" tone={result().error ? "destructive" : "3"}>
          {summary(result())}
        </Txt>}
      </If>
    </View>
  );
}
