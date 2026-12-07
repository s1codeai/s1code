import { platform, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { cancelPairing, confirmPairing, previewPairing } from "../../store/environments";
import type { PairingPreview } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { showToast } from "../../ui/Toast";
import { pairRequest, receivePairingLinks } from "./actions";

type Preview = PairingPreview & { attemptId: string };

const defaultDeviceName = () => (platform.os === "web" ? t("remote.pair.webDevice") : t("remote.pair.appDevice"));
const looksLikeLink = (value: string) => /^[a-z][a-z0-9+.-]*:\/\//i.test(value.trim()) && value.includes("#");

export function PairDialogHost() {
  const address = signal("");
  const code = signal("");
  const deviceName = signal("");
  const preview = signal<Preview | null>(null);
  const error = signal<string | null>(null);
  const busy = signal(false);
  const route = () => pairRequest()?.route;
  const reset = () => {
    address.set("");
    code.set("");
    deviceName.set("");
    preview.set(null);
    error.set(null);
  };
  const show = (found: PairingPreview) => {
    if (found.code || !found.attemptId) {
      preview.set(null);
      error.set(failureText(found.code));
      return;
    }
    preview.set({ ...found, attemptId: found.attemptId });
    deviceName.set(defaultDeviceName());
    error.set(null);
  };
  watch(() => true, receivePairingLinks);
  watch(() => pairRequest()?.preview, (incoming) => {
    if (incoming) show(incoming);
  });
  const abandon = () => {
    const attempt = preview();
    if (attempt) cancelPairing(attempt.attemptId);
    preview.set(null);
  };
  const close = () => {
    if (busy()) return;
    abandon();
    pairRequest.set(null);
    reset();
  };
  const run = async (step: () => Promise<void>) => {
    busy.set(true);
    error.set(null);
    try {
      await step();
    } catch {
      error.set(failureText(null));
    } finally {
      busy.set(false);
    }
  };
  const needsCode = () => !looksLikeLink(address());
  const canInspect = () => address().trim() !== "" && (!needsCode() || code().trim() !== "");
  const inspect = () => run(async () => {
    show(await previewPairing(address(), needsCode() ? code() : undefined, route()?.envId));
  });
  const connect = (attempt: Preview) => run(async () => {
    const result = await confirmPairing(attempt.attemptId, deviceName() || defaultDeviceName());
    if (!result.ok) {
      if (result.code === "pairingExpired") preview.set(null);
      error.set(failureText(result.code));
      return;
    }
    const name = attempt.label ?? attempt.origin ?? "";
    const added = route();
    preview.set(null);
    busy.set(false);
    close();
    showToast(() => (added ? t("remote.route.added", { name }) : t("remote.pair.connected", { name })));
  });
  const back = () => {
    if (busy()) return;
    abandon();
    error.set(null);
  };
  const hint = () => {
    if (preview()) return t("remote.pair.deviceHint");
    return route() ? t("remote.route.hint") : t("remote.pair.linkHint");
  };
  const title = () => {
    if (preview()) return route() ? t("remote.route.confirmTitle") : t("remote.pair.confirmTitle");
    const target = route();
    return target ? t("remote.route.title", { name: target.name }) : t("remote.pair.title");
  };
  return (
    <Dialog
      testID="pair-dialog"
      open={pairRequest() !== null}
      title={title()}
      closeLabel={t("common.close")}
      onOpen={() => {}}
      onOpenChange={(open) => {
        if (!open) close();
      }}
      actions={
        <If
          when={preview()}
          else={
            <>
              <Button label={t("common.cancel")} disabled={busy()} onPress={close} testID="pair-cancel" />
              <Button
                variant="solid"
                label={t("remote.pair.continue")}
                busy={busy()}
                disabled={busy() || !canInspect()}
                onPress={() => void inspect()}
                testID="pair-continue"
              />
            </>
          }
        >
          {(attempt) => (
            <>
              <Button label={t("remote.pair.back")} disabled={busy()} onPress={back} testID="pair-back" />
              <Button
                variant="solid"
                label={route() ? t("remote.route.add") : t("remote.pair.connect")}
                busy={busy()}
                disabled={busy()}
                onPress={() => void connect(attempt())}
                testID="pair-connect"
              />
            </>
          )}
        </If>
      }
    >
      <View class="gap-2">
        <If
          when={preview()}
          else={
            <>
              <TextField
                testID="pair-link"
                label={t("remote.pair.link")}
                placeholder={t("remote.pair.linkPlaceholder")}
                value={address()}
                mono
                width="full"
                autoFocus
                submitOnly
                onEdit={(value) => {
                  address.set(value);
                  error.set(null);
                }}
                onCommit={() => {
                  if (canInspect()) void inspect();
                }}
              />
              <If when={needsCode() && address().trim() !== ""}>
                <TextField
                  testID="pair-code"
                  label={t("remote.pair.code")}
                  placeholder={t("remote.pair.codePlaceholder")}
                  value={code()}
                  mono
                  width="full"
                  submitOnly
                  onEdit={(value) => {
                    code.set(value);
                    error.set(null);
                  }}
                  onCommit={() => {
                    if (canInspect()) void inspect();
                  }}
                />
              </If>
            </>
          }
        >
          {(attempt) => (
            <>
              <View testID="pair-preview" class="flex-row items-center gap-2 rounded-(--radius-row) bg-surface-1 px-2.5 py-2">
                <Icon name="cloud" size={14} tone="3" />
                <View class="min-w-0 flex-1">
                  <Txt weight="medium" lines={1} shrink>{attempt().label ?? attempt().origin ?? ""}</Txt>
                  <If when={attempt().origin}>
                    {(origin) => <Txt size="code" tone="3" lines={1} shrink>{origin()}</Txt>}
                  </If>
                </View>
              </View>
              <TextField
                testID="pair-device-name"
                label={t("remote.pair.deviceName")}
                placeholder={defaultDeviceName()}
                value={deviceName()}
                width="full"
                submitOnly
                onEdit={(value) => deviceName.set(value)}
                onCommit={() => void connect(attempt())}
              />
            </>
          )}
        </If>
        <If
          when={error()}
          else={
            <Txt size="small" tone="3">{hint()}</Txt>
          }
        >
          {(message) => <Txt testID="pair-error" size="small" tone="destructive">{message()}</Txt>}
        </If>
      </View>
    </Dialog>
  );
}
