import { mount, signal } from "nsh";
import { Application, isAvailable, Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { Head } from "nsh/web";
import { watchUpdateResults } from "./src/features/updates/results";
import { restoreClientStorage } from "./src/features/shell/storage";
import { watchApprovals, watchDeliveryFailures, watchFinished, watchGuideNotifications } from "./src/features/shell/notify";
import { setWindowFocused } from "./src/lib/windowFocus";
import { Shell } from "./src/features/shell/Shell";
import { installExits } from "./src/features/shell/lifecycle";
import { watchDaemonInfo } from "./src/features/settings/daemon";
import { ChatHostContext } from "./src/features/thread/host";
import { projectHost } from "./src/features/workstream/chat/host";
import { cancelPendingConfirmation } from "./src/shared/confirm";
import { watchProblems } from "./src/shared/feedback";
import { boot, refreshCurrentGitStatus } from "./src/store/selection";
import { trackCodeFont } from "./src/ui/appearance";
import { themeBuiltInScrollbars } from "./src/ui/scrollbar";

const windowOpen = signal(true);

void restoreClientStorage("launch").then(boot);
trackCodeFont();
themeBuiltInScrollbars();
watchUpdateResults();
watchDaemonInfo();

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
    <ChatHostContext.Provider value={projectHost}><Shell /></ChatHostContext.Provider>
  </Window>
));
