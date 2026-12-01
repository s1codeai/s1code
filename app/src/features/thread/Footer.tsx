import { Clipboard, View } from "nsh";
import { t } from "nsh/i18n";
import { formatStamp } from "../../i18n/format";
import { item } from "../../store/client";
import { IconButton } from "../../ui/IconButton";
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
    <View class="flex-row items-center gap-2">
      <IconButton icon="copy" iconSize={14} size={24} label={t("thread.copy")} onPress={copy} testID="copy-answer" />
      <Txt tone="4">{formatStamp(props.endedAt, prefs().timeFormat)}</Txt>
    </View>
  );
}
