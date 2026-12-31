import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { AppMark } from "../../ui/AppMark";
import { Button } from "../../ui/Button";
import { TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { prefsHydration } from "../settings/prefs";
import { restoreClientStorage } from "../shell/storage";

const passed = signal(false);
export const storageFailed = () => prefsHydration() === "failed" && !passed();

export function StorageFailed() {
  const retry = task(() => restoreClientStorage("launch"));
  return (
    <View testID="storage-failed" class="h-full flex-1 bg-background">
      <TitleBar left right />
      <View class="flex-1 items-center justify-center px-6 pb-10">
        <View class="w-full max-w-96 items-center gap-3">
          <AppMark />
          <Txt size="heading" weight="medium">{t("welcome.loadFailed")}</Txt>
          <Txt tone="3">{t("welcome.storageHint")}</Txt>
          <View class="flex-row flex-wrap items-center justify-center gap-2">
            <Button label={t("welcome.continue")} testID="storage-continue" variant="outline" disabled={retry.busy()} onPress={() => passed.set(true)} />
            <Button label={t("remote.retry")} testID="storage-retry" variant="solid" busy={retry.busy()} disabled={retry.busy()} onPress={() => void retry()} />
          </View>
        </View>
      </View>
    </View>
  );
}
