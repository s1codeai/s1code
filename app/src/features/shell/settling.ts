import { drawerOpen, settingsOpen } from "../../shared/dialogs";
import { activeSideChat } from "../../shared/panes";
import { catalogReady, environments, isOnline } from "../../store/session";
import { currentEnvId, currentThreadId } from "../../store/selection";
import { isNarrow } from "../../ui/layout";
import { settle, settleOn } from "../../ui/motion";

export function trackSettling() {
  settle(900);
  settleOn(catalogReady, 600);
  settleOn(() => environments().filter((env) => isOnline(env.envId)).map((env) => env.envId).join(), 700);
  settleOn(() => `${currentEnvId()}:${currentThreadId()}`);
  settleOn(() => activeSideChat()?.threadId);
  settleOn(isNarrow);
  settleOn(drawerOpen);
  settleOn(settingsOpen);
}
