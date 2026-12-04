import { View } from "nsh";
import { t } from "nsh/i18n";
import { Button } from "../../ui/Button";
import { Frame } from "../../ui/Frame";
import { Glyph } from "../../ui/Glyph";
import { Txt } from "../../ui/Txt";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";
import { disarmFresh } from "./fresh";

export function FreshSessionBanner() {
  const scope = ThreadScopeContext();
  return (
    <Frame kind="dock" testID={scopedTestId(scope, "fresh-session")}>
      <View class="min-w-0 flex-row items-center gap-2">
        <Glyph kind="focus" />
        <View class="min-w-0 flex-1 gap-0.5">
          <Txt weight="medium" lines={1}>
            {t("composer.fresh.title")}
          </Txt>
          <Txt size="small" tone="3" lines={2}>
            {t("composer.fresh.detail")}
          </Txt>
        </View>
        <Button
          label={t("composer.fresh.keep")}
          testID={scopedTestId(scope, "fresh-session-keep")}
          onPress={() => {
            const threadId = scope.threadId();
            if (threadId) disarmFresh(threadId);
          }}
        />
      </View>
    </Frame>
  );
}
