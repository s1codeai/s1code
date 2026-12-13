import { mount, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { restoreLocale } from "../src/i18n/locale";
import { restoreTheme } from "../src/ui/appearance";
import { BarTrend, type TrendSeries } from "../src/ui/UsageCharts";
import { warningStatus, StatusLine } from "../src/ui/Status";
import { Txt } from "../src/ui/Txt";

const series: TrendSeries[] = [
  { id: "claude", label: "Claude Code", hue: "claude" },
  { id: "codex", label: "Codex", hue: "codex" },
  { id: "gemini", label: "Gemini", hue: "agy" },
];

const points = [21, 29, 42, 53, 36, 45, 33].map((value, index) => ({
  tick: String(index + 1), label: "2026-12-0" + String(index + 1), value, detail: String(value) + "k",
  series: [
    { value: 6, detail: "6k" },
    { value: value - 10, detail: String(value - 10) + "k" },
    { value: 4, detail: "4k" },
  ],
}));

restoreLocale();
restoreTheme();
mount(() => (
  <Window id="main">
    <View class="h-full w-full items-center justify-center bg-background">
      <View class="w-full max-w-[580px] gap-4 p-5">
        <Txt size="heading" weight="semibold">{t("usage.trendTotal")}</Txt>
        <BarTrend label={t("usage.trendTotal")} points={points} series={series} testID="sample-trend"
          totalLabel={t("usage.trendTotal")} formatTick={(value) => String(value) + "k"} />
        <StatusLine testID="sample-status" status={warningStatus("Workspace check failed. The selected folder could not be opened because it moved. Choose its current location to continue.")} />
      </View>
    </View>
  </Window>
));
