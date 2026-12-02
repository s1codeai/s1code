import { Clipboard, View } from "nsh";
import { t } from "nsh/i18n";
import { formatStamp } from "../../i18n/format";
import { item, timelineNow } from "../../store/client";
import { IconButton } from "../../ui/IconButton";
import { Tip } from "../../ui/Tip";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { prefs } from "../settings/prefs";

export function Footer(props: { itemId: string; endedAt: number }) {
  const copy = () => {
    const text = item(props.itemId)?.text ?? "";
    Clipboard.writeText(text)
      .then((result) => showToast(() => (result === "failed" ? t("toast.copyFailed") : t("toast.copied"))))
      .catch(() => showToast(() => t("toast.copyFailed")));
  };
  return (
    <View class="-ml-[5px] flex-row items-center gap-1">
      <IconButton
        icon="copy"
        iconSize={14}
        size={24}
        label={t("thread.copy")}
        tooltip={<Tip label={t("thread.copy")} placement="bottom" />}
        onPress={copy}
        testID="copy-answer"
      />
      <View class="pl-1">
        <Txt tone="4" tabular>
          {formatStamp(props.endedAt, prefs().timeFormat, timelineNow())}
        </Txt>
      </View>
    </View>
  );
}
