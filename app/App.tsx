import { mount, signal } from "nsh";
import { Application, isAvailable, Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { setWindowFocused, watchApprovals } from "./src/features/shell/notify";
import { Shell } from "./src/features/shell/Shell";
import { restoreLocale } from "./src/i18n/locale";
import { boot } from "./src/store/client";
import { restoreTheme } from "./src/ui/appearance";

const windowOpen = signal(true);

restoreLocale();
restoreTheme();
void boot();

if (isAvailable) {
  Application.setQuitMode("explicit");
  Application.on("reopen", () => windowOpen.set(true));
  watchApprovals(() => windowOpen.set(true));
}

mount(() => (
  <Window
    id="main"
    title={t("app.title")}
    titleBar={{ style: "hidden", height: 44 }}
    minSize={{ width: 360, height: 480 }}
    open={windowOpen()}
    onOpenChange={(event) => {
      windowOpen.set(event.open);
      if (!event.open) setWindowFocused(false);
    }}
    onFocusChange={(event) => setWindowFocused(event.focused)}
  >
    {Shell}
  </Window>
));
