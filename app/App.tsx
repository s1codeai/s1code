import { mount, signal } from "nsh";
import { Application, isAvailable, Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { Head } from "nsh/web";
import { prefs, restorePrefs } from "./src/features/settings/prefs";
import { initAppUpdater } from "./src/store/updates";
import { announceUpgrade, runFailures, watchUpdateResults } from "./src/features/updates/results";
import { restoreSeen } from "./src/features/sidebar/view";
import { watchApprovals, watchDeliveryFailures, watchFinished, watchGuideNotifications } from "./src/features/shell/notify";
import { setWindowFocused } from "./src/lib/windowFocus";
import { Shell } from "./src/features/shell/Shell";
import { installExits } from "./src/features/shell/lifecycle";
import { watchDaemonInfo } from "./src/features/settings/daemon";
import { cancelPendingConfirmation } from "./src/shared/confirm";
import { watchProblems } from "./src/shared/feedback";
import { restoreDrafts } from "./src/shared/drafts";
import { restoreLocale } from "./src/i18n/locale";
import { restorePersisted } from "./src/lib/persisted";
import { boot, refreshCurrentGitStatus } from "./src/store/selection";
import { restoreTheme, trackCodeFont } from "./src/ui/appearance";

const windowOpen = signal(true);

restoreLocale();
restoreTheme();
trackCodeFont();
watchUpdateResults();
watchDaemonInfo();
void restorePrefs().then(() => initAppUpdater(prefs().updateChannel, { upgraded: announceUpgrade, failures: runFailures }));
void restoreSeen();
void Promise.all([restorePersisted(), restoreDrafts()]).then(boot);

watchGuideNotifications(() => windowOpen.set(true), isAvailable);
watchDeliveryFailures();
watchProblems();

if (isAvailable) {
  Application.setQuitMode("explicit");
  const showMain = () => {
    windowOpen.set(true);
    const main = Window.get("main");
    main?.show();
    main?.focus();
  };
  Application.on("reopen", showMain);
  installExits(showMain);
  watchApprovals(() => windowOpen.set(true));
  watchFinished(() => windowOpen.set(true));
}

mount(() => (
  <Window
    id="main"
    title={t("app.title")}
    titleBar={{ style: "hidden", height: 40 }}
    minSize={{ width: 360, height: 480 }}
    defaultSize={{ width: 1280, height: 820 }}
    restoreBounds
    open={windowOpen()}
    onOpenChange={(event) => {
      windowOpen.set(event.open);
      if (!event.open) {
        cancelPendingConfirmation();
        setWindowFocused(false);
      }
    }}
    onFocusChange={(event) => {
      setWindowFocused(event.focused);
      if (event.focused) refreshCurrentGitStatus();
    }}
  >
    <Head lang={t("app.lang")} />
    <Shell />
  </Window>
));
