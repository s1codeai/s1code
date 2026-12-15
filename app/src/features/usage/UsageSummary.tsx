import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { isNarrow, isWide } from "../../ui/layout";
import { SettingBlock } from "../../ui/Setting";
import { SkeletonTxt } from "../../ui/Skeleton";
import { StatusLine, type Status } from "../../ui/Status";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { compactNumber, formatCost, periodTotal, requestCount, wholeNumber, type HeatDay, type PeriodTotal } from "./usage";

function PeriodFigure(props: { label: string; total: PeriodTotal; loading: boolean; testID: string }) {
  const amount = () => formatCost(props.total.cost, props.total.partial);
  const requests = () => requestCount(props.total.requests);
  return (
    <View testID={props.testID} class="min-w-0 gap-1.5"
      classList={{ "flex-1": isWide(), "flex-row items-center justify-between": !isWide() }}
      tooltip={props.loading ? undefined : <Tip label={t("usage.tokenCount", { count: wholeNumber(props.total.tokens) })} detail={t("usage.costBasis")} placement="top" />}>
      <View class="gap-1">
        <Txt size="small" weight="medium" tone="2">{props.label}</Txt>
        <View class="flex-row items-baseline gap-1.5">
          <SkeletonTxt loading={props.loading} bar="w-[72px]" size={isWide() ? "stat" : "hero"} weight="semibold" tabular>{compactNumber(props.total.tokens, "en")}</SkeletonTxt>
          <Txt size="small" tone="3">{t("usage.tokensLabel")}</Txt>
        </View>
      </View>
      <View class="gap-x-2 gap-y-0.5" classList={{ "flex-row flex-wrap items-baseline": isWide(), "items-end": !isWide() }}>
        <SkeletonTxt loading={props.loading} bar="w-16" size="title" weight="medium" tabular>{amount()}</SkeletonTxt>
        <SkeletonTxt loading={props.loading} bar="w-20" size="small" tone="3" tabular>{requests()}</SkeletonTxt>
      </View>
    </View>
  );
}

function Divider() {
  return <View class="bg-line-1" classList={{ "w-px": isWide(), "h-px": !isWide() }} />;
}

export function UsageSummary(props: { days: HeatDay[]; loading: boolean; note: Status | null }) {
  const today = computed(() => periodTotal(props.days, 1));
  const week = computed(() => periodTotal(props.days, 7));
  const month = computed(() => periodTotal(props.days, 30));
  return (
    <SettingBlock testID={props.loading ? "usage-loading" : "usage-total"} label={props.loading ? t("usage.loading") : undefined}>
      <View class="gap-3 px-1 py-1">
        <View classList={{ "flex-row gap-4": isWide(), "gap-2.5": !isWide() }}>
          <PeriodFigure testID="usage-summary-today" label={t("usage.summary.today")} total={today()} loading={props.loading} />
          <Divider />
          <PeriodFigure testID="usage-summary-week" label={t("usage.summary.week")} total={week()} loading={props.loading} />
          <Divider />
          <PeriodFigure testID="usage-summary-month" label={t("usage.summary.month")} total={month()} loading={props.loading} />
        </View>
        <StatusLine testID="usage-note" status={props.note} hint={month().partial ? t("usage.summary.partial") : t("usage.summary.basis")} multiline={isNarrow()} />
      </View>
    </SettingBlock>
  );
}
