import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Probe } from "s1-spike-native";
import { hotTag } from "../hot";
import { streamEndToEnd, streamInfo, streamStats, timelineState } from "../store/spike";

const socket = signal("-");
Probe.localSocket("/tmp/s1-spike-missing.sock").then((result) => socket.set(result));
Probe.naiveSignalWrite().then((result) => console.log(`[spike] naive-signal-write ${result}`));

export function StatusBar() {
  const stats = () => streamStats();
  return (
    <View class="gap-0.5 border-t border-line-1 px-4 py-1.5">
      <Text testID="status-stream" class="text-[12px] leading-[16px] text-text-3">
        {t("status.stream", {
          mode: streamInfo().mode || "-",
          batches: streamInfo().batches,
          rate: stats() ? stats()!.rate.toFixed(1) : "-",
          js: streamEndToEnd().rate,
          latency: streamEndToEnd().avg.toFixed(1),
          max: streamEndToEnd().max,
        })}
      </Text>
      <View class="flex-row gap-4">
        <Text testID="status-threads" class="text-[12px] leading-[16px] text-text-4">
          {t("status.threads", { engine: stats()?.engineThread ?? "-", producer: stats()?.producerThread ?? "-" })}
        </Text>
        <Text testID="status-rows" class="text-[12px] leading-[16px] text-text-4">
          {t("status.rows", { count: timelineState().ids.length, loads: timelineState().loads })}
        </Text>
        <Text testID="status-build" class="text-[12px] leading-[16px] text-text-4">
          {t("status.build", { rust: Probe.buildTag(), tsx: hotTag, target: Probe.target() })}
        </Text>
        <Text testID="status-socket" class="text-[12px] leading-[16px] text-text-4">
          {t("status.socket", { result: socket() })}
        </Text>
      </View>
      <View class="flex-row gap-4">
        <Text testID="probe-reload" class="text-[12px] leading-[16px] text-text-4">{t("probe.reload")}</Text>
        <Text testID="probe-only-en" class="text-[12px] leading-[16px] text-text-4">{t("probe.onlyEn")}</Text>
        <Text testID="probe-missing" class="text-[12px] leading-[16px] text-text-4">{t("probe.missing")}</Text>
      </View>
    </View>
  );
}
