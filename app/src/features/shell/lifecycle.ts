import { platform } from "nsh";
import { Application, isAvailable, Tray } from "nsh/desktop";
import { t } from "nsh/i18n";
import { desktopText } from "../../i18n/locale";
import { task, watch } from "../../lib/reactive";
import { askConfirm } from "../../shared/confirm";
import { reportAsync } from "../../shared/feedback";
import { stopLocalForQuit } from "../../store/environments";
import { localOnline } from "../../store/session";
import { currentDaemonInfo } from "../settings/daemon";

export const desktopExit = isAvailable && (platform.os === "windows" || platform.os === "macos");
export function canStopLocal() {
  const info = currentDaemonInfo();
  return desktopExit && localOnline() && info !== null && !info.stopUnavailable;
}

export const quitApp = () => Application.quit();

const stopAndQuit = task(async () => {
  await reportAsync(stopLocalForQuit().then((result) => {
    if (result.ok) quitApp();
    return result;
  }));
});

export const stoppingLocal = stopAndQuit.busy;

export const quitCompletely = task(async () => {
  if (!canStopLocal()) return;
  const daemon = currentDaemonInfo();
  const confirmed = await askConfirm({
    title: t("desktop.quitAllTitle"),
    target: { icon: "laptop", name: desktopText("settings.env.thisMac") },
    body: t("desktop.quitAllBody"),
    action: t("desktop.quitAll"),
    destructive: true,
  });
  if (confirmed && canStopLocal() && currentDaemonInfo() === daemon) await stopAndQuit();
});

export function installTray(show: () => void) {
  if (platform.os !== "windows") return;
  watch(() => ({
    open: t("desktop.show"),
    quit: t("desktop.quit"),
    stop: t("desktop.quitAll"),
    available: canStopLocal(),
    stopping: stoppingLocal(),
    busy: quitCompletely.busy(),
  }), (state) => {
    Tray.set({
      tooltip: "s1code",
      onClick: show,
      menu: [
        { label: state.open, onSelect: show },
        { type: "separator" },
        { label: state.quit, disabled: state.stopping, onSelect: quitApp },
        { label: state.stop, disabled: state.busy || !state.available, onSelect: () => {
          show();
          void quitCompletely();
        } },
      ],
    });
  });
}
