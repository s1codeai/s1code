import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { isWide } from "../../ui/layout";
import { SettingBlock } from "../../ui/Setting";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { compactNumber, formatCost, periodTotal, requestCount, wholeNumber, type HeatDay, type PeriodTotal } from "./usage";

function PeriodFigure(props: { label: string; total: PeriodTotal; testID: string }) {
  const amount = () => formatCost(props.total.cost, props.total.partial);
  const requests = () => requestCount(props.total.requests);
  return (
    <View testID={props.testID} class="min-w-0 gap-1.5"
      classList={{ "flex-1": isWide(), "flex-row items-center justify-between": !isWide() }}
      tooltip={<Tip label={t("usage.tokenCount", { count: wholeNumber(props.total.tokens) })} detail={t("usage.costBasis")} placement="top" />}>
      <View class="gap-1">
        <Txt size="small" weight="medium" tone="2">{props.label}</Txt>
        <View class="flex-row items-baseline gap-1.5">
          <Txt size={isWide() ? "stat" : "hero"} weight="semibold" tabular>{compactNumber(props.total.tokens, "en")}</Txt>
          <Txt size="small" tone="3">{t("usage.tokensLabel")}</Txt>
        </View>
      </View>
      <View class="gap-x-2 gap-y-0.5" classList={{ "flex-row flex-wrap items-baseline": isWide(), "items-end": !isWide() }}>
        <Txt size="title" weight="medium" tabular>{amount()}</Txt>
        <Txt size="small" tone="3" tabular>{requests()}</Txt>
      </View>
    </View>
  );
}

function Divider() {
  return <View class="bg-line-1" classList={{ "w-px": isWide(), "h-px": !isWide() }} />;
}

export function UsageSummary(props: { days: HeatDay[] }) {
  const today = computed(() => periodTotal(props.days, 1));
  const week = computed(() => periodTotal(props.days, 7));
  const month = computed(() => periodTotal(props.days, 30));
  return (
    <SettingBlock testID="usage-total">
      <View class="gap-3 px-1 py-1">
        <View classList={{ "flex-row gap-4": isWide(), "gap-2.5": !isWide() }}>
          <PeriodFigure testID="usage-summary-today" label={t("usage.summary.today")} total={today()} />
          <Divider />
          <PeriodFigure testID="usage-summary-week" label={t("usage.summary.week")} total={week()} />
          <Divider />
          <PeriodFigure testID="usage-summary-month" label={t("usage.summary.month")} total={month()} />
        </View>
        <Txt size="kbd" tone="3">{month().partial ? t("usage.summary.partial") : t("usage.summary.basis")}</Txt>
      </View>
    </SettingBlock>
  );
}
