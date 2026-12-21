import { computed, resource, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { loadForgeStack } from "../../store/forge";
import type { PullRequestPanelStackView, PullRequestPanelView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Txt } from "../../ui/Txt";
import { StackRow } from "../workbench/PullRequestStack";
import type { DetailProps } from "./PullRequestDetail";
import { scrollbarTheme } from "../../ui/scrollbar";

export function useReviewStack(props: DetailProps, online: () => string | null, panel: () => PullRequestPanelView | undefined) {
  const stackKey = computed(() => !props.useActions && online() && panel()?.state === "open" && panel()?.headSha
    ? JSON.stringify([props.scopeKey, panel()?.baseBranch, panel()?.headBranch, panel()?.headSha]) : null);
  const stackData = resource(stackKey, () => loadForgeStack(props.target, panel()?.baseBranch ?? "", panel()?.headBranch ?? ""));
  const held = signal<{ scope: string; stack: PullRequestPanelStackView }>();
  watch(stackData, (reply) => {
    if (reply?.stack && stackKey()) held.set({ scope: props.scopeKey, stack: reply.stack });
  });
  const stack = () => stackData()?.stack ?? (held()?.scope === props.scopeKey ? held()?.stack : undefined);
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
        {(value) => <View class="shrink-0 gap-1 border-b border-line-1 px-4 py-2" testID="pr-stack">
          <Txt size="small" weight="medium">{value().kind === "native" ? t("pr.nativeStack", { base: value().base }) : t("pr.derivedStack", { base: value().base })}</Txt>
          <Scroll scrollbar={scrollbarTheme} smoothWheel class="max-h-28">
            <Each of={value().layers} key={(layer) => layer.number}>
              {(layer) => <StackRow layer={layer()} active={layer().number === props.target.number} open={() => openLayer(layer().number, layer().title ?? layer().headBranch)} />}
            </Each>
          </Scroll>
          <Txt size="small" tone="3">{t("review.mergeRange", {
            range: (value().kind === "native" ? value().layers.slice(0, value().layers.findIndex((layer) => layer.number === props.target.number) + 1)
              .filter((layer) => layer.state !== "merged").map((layer) => layer.number) : [props.target.number]).map((number) => `#${number}`).join(" → "),
            base: value().kind === "native" ? value().base : panel()?.baseBranch ?? value().base,
          })}</Txt>
        </View>}
      </If>
    </>,
  };
}
