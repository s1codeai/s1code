import { computed, resource, View } from "nsh";
import { t } from "nsh/i18n";
import { loadForgeStack } from "../../store/forge";
import type { PullRequestPanelStackView, PullRequestPanelView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Txt } from "../../ui/Txt";
import { StackHead, StackRow } from "../workbench/PullRequestStack";
import type { DetailProps } from "./PullRequestDetail";

export function useReviewStack(props: DetailProps, online: () => string | null, panel: () => PullRequestPanelView | undefined) {
  const stackKey = computed(() => !props.useActions && online() && panel()?.state === "open" && panel()?.headSha
    ? JSON.stringify([props.scopeKey, panel()?.baseBranch, panel()?.headBranch, panel()?.headSha]) : null);
  const stackData = resource(stackKey, () => loadForgeStack(props.target, panel()?.baseBranch ?? "", panel()?.headBranch ?? ""));
  const held = computed<{ scope: string; stack: PullRequestPanelStackView } | undefined>((previous) => {
    const reply = stackData();
    return reply?.stack && stackKey() ? { scope: props.scopeKey, stack: reply.stack } : previous;
  });
  const stack = () => {
    const saved = held();
    return stackData()?.stack ?? (saved?.scope === props.scopeKey ? saved.stack : undefined);
  };
  const stackFailed = () => stackKey() && !stackData.loading() && (stackData.error() || stackData()?.error
    || stack()?.fresh === false || (props.stackMerge && !stack()));
  const blockMerge = () => Boolean(props.stackMerge || (stackKey() && (stackData.loading() || stackFailed() || stack())));
  const openLayer = (number: number, title: string) => {
    const { host, repository } = props.target;
    const url = `https://${host}/${repository}/pull/${number}`;
    props.onOpenLayer?.(url, title, props.target);
  };
  return {
    blockMerge,
    visible: () => Boolean(stack() || stackFailed() || (stackKey() && stackData.loading())),
    refresh: () => { if (stackKey()) stackData.refetch(); },
    render: () => <>
      <If when={stackKey() && stackData.loading() && !stack()}>
        <View class="px-4 py-1"><Txt size="small" tone="3">{t("review.checkingStack")}</Txt></View>
      </If>
      <If when={stackFailed()}>
        <Button size="small" label={t("review.retryStack")} icon="refresh" onPress={() => stackData.refetch()} />
      </If>
      <If when={stack()}>
        {(value) => <View class="shrink-0" testID="pr-stack">
          <StackHead stack={value()} />
          <Each of={value().layers} key={(layer) => layer.number}>
            {(layer) => <StackRow layer={layer()} first={layer().number === value().layers[0]?.number}
              active={layer().number === props.target.number} open={() => openLayer(layer().number, layer().title ?? layer().headBranch)} />}
          </Each>
          <View class="px-3 pt-1"><Txt size="small" tone="3">{t("review.mergeRange", {
            range: (value().kind === "native" ? value().layers.slice(0, value().layers.findIndex((layer) => layer.number === props.target.number) + 1)
              .filter((layer) => layer.state !== "merged").map((layer) => layer.number) : [props.target.number]).map((number) => `#${number}`).join(" → "),
            base: value().kind === "native" ? value().base : panel()?.baseBranch ?? value().base,
          })}</Txt></View>
        </View>}
      </If>
    </>,
  };
}
