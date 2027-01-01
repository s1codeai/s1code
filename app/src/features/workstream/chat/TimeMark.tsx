import { View } from "nsh";
import { t } from "nsh/i18n";
import { formatClock, formatDay } from "../../../i18n/format";
import { Txt } from "../../../ui/Txt";
import { prefs } from "../../settings/prefs";
import { sidebarNow } from "../../sidebar/view";
import { scopedTestId, ThreadScopeContext } from "../../thread/scope";

function clock(at: number): string {
  const mode = prefs().timeFormat;
  return formatClock(at, mode === "relative" ? "24h" : mode, at);
}

function dayOf(at: number): string {
  const day = new Date(at);
  return [day.getFullYear(), day.getMonth() + 1, day.getDate()].map((part) => String(part).padStart(2, "0")).join("-");
}

export const dateAndTime = (at: number) => t("time.dateTime", { date: formatDay(dayOf(at), sidebarNow()), time: clock(at) });

export function TimeMark(props: { at: number }) {
  const scope = ThreadScopeContext();
  return (
    <View class="w-full items-center" testID={scopedTestId(scope, "time-mark")}>
      <Txt size="small" tone="4" tabular>{dateAndTime(props.at)}</Txt>
    </View>
  );
}
