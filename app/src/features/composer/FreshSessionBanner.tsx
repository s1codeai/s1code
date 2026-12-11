import { t } from "nsh/i18n";
import { Button } from "../../ui/Button";
import { Notice } from "../../ui/Notice";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";
import { disarmFresh } from "./fresh";

export function FreshSessionBanner() {
  const scope = ThreadScopeContext();
  return (
    <Notice
      glyph="focus"
      title={t("composer.fresh.title")}
      detail={t("composer.fresh.detail")}
      testID={scopedTestId(scope, "fresh-session")}
      actions={
        <Button
          label={t("composer.fresh.keep")}
          testID={scopedTestId(scope, "fresh-session-keep")}
          onPress={() => {
            const threadId = scope.threadId();
            if (threadId) disarmFresh(threadId);
          }}
        />
      }
    />
  );
}
