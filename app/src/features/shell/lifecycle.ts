import { platform } from "nsh";
import { Application, isAvailable, Tray } from "nsh/desktop";
import { t } from "nsh/i18n";
import icon from "../../../assets/logo/app-icon.svg";
import { desktopText } from "../../i18n/locale";
import { task, watch } from "../../lib/reactive";
import { askConfirm } from "../../shared/confirm";
import { reportAsync } from "../../shared/feedback";
import { stopLocalForQuit } from "../../store/environments";
import { localOnline } from "../../store/session";
import { currentDaemonInfo } from "../settings/daemon";

export const desktopExit = isAvailable && (platform.os === "windows" || platform.os === "macos");
export const canStopLocal = () => desktopExit && localOnline() && !currentDaemonInfo()?.stopUnavailable;
export const quitApp = () => Application.quit();

export const quitCompletely = task(async () => {
  if (!canStopLocal()) return;
  const confirmed = await askConfirm({
    title: t("desktop.quitAllTitle"),
    target: { icon: "laptop", name: desktopText("settings.env.thisMac") },
    body: t("desktop.quitAllBody"),
    action: t("desktop.quitAll"),
    destructive: true,
  });
  if (!confirmed || !canStopLocal()) return;
  await reportAsync(stopLocalForQuit().then((result) => {
    if (result.ok) quitApp();
    return result;
  }));
});

export function installTray(show: () => void) {
  if (platform.os !== "windows") return;
  watch(() => ({
    open: t("desktop.show"),
    quit: t("desktop.quit"),
    stop: t("desktop.quitAll"),
    available: canStopLocal(),
    busy: quitCompletely.busy(),
  }), (state) => {
    Tray.set({
      icon,
      tooltip: "s1code",
      onClick: show,
      menu: [
        { label: state.open, onSelect: show },
        { type: "separator" },
        { label: state.quit, disabled: state.busy, onSelect: quitApp },
        { label: state.stop, disabled: state.busy || !state.available, onSelect: () => {
          show();
          void quitCompletely();
        } },
      ],
    });
  });
}
