import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { latest, task, watch } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { cancelPairing, confirmPairing, previewPairing } from "../../store/environments";
import type { PairingPreview } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { errorStatus, StatusLine } from "../../ui/Status";
import { showToast } from "../../ui/Toast";
import { defaultDeviceName, pairRequest, receivePairingLinks } from "./actions";

type Preview = PairingPreview & { attemptId: string };

const looksLikeLink = (value: string) => /^[a-z][a-z0-9+.-]*:\/\//i.test(value.trim()) && value.includes("#");

export function PairDialogHost() {
  const address = signal("");
  const code = signal("");
  const deviceName = signal("");
  const preview = signal<Preview | null>(null);
  const checking = signal(false);
  const previewRequest = latest();
  const reviewing = () => checking() || !!preview();
  const error = signal<string | null>(null);
  const route = () => pairRequest()?.route;
  const show = (found: PairingPreview) => {
    if (found.code || !found.attemptId) {
      preview.set(null);
      error.set(failureText(found.code));
      return;
    }
    preview.set({ ...found, attemptId: found.attemptId });
    error.set(null);
  };
  const abandon = () => {
    previewRequest();
    checking.set(false);
    const attempt = preview();
    if (attempt) cancelPairing(attempt.attemptId);
    preview.set(null);
  };
  const read = async (request: Promise<PairingPreview>) => {
    const current = previewRequest();
    checking.set(true);
    deviceName.set(defaultDeviceName());
    error.set(null);
    try {
      const found = await request;
      if (current()) show(found);
      else if (found.attemptId) cancelPairing(found.attemptId);
    } catch {
      if (current()) error.set(failureText(null));
    } finally {
      if (current()) checking.set(false);
    }
  };
  watch(() => true, receivePairingLinks);
  watch(pairRequest, (request) => {
    abandon();
    address.set("");
    code.set("");
    deviceName.set("");
    error.set(null);
    if (request?.incoming) void read(request.incoming);
  });
  const needsCode = () => !looksLikeLink(address());
  const canInspect = () => address().trim() !== "" && (!needsCode() || code().trim() !== "");
  const inspect = () => read(previewPairing(address(), needsCode() ? code() : undefined, route()?.envId));
  const connect = task(async () => {
    const attempt = preview();
    if (!attempt) return;
    error.set(null);
    const result = await confirmPairing(attempt.attemptId, deviceName() || defaultDeviceName()).catch(() => null);
    if (preview() !== attempt) return;
    if (!result) return error.set(failureText(null));
    if (!result.ok) {
      if (result.code === "pairingExpired") preview.set(null);
      error.set(failureText(result.code));
      return;
    }
    const name = attempt.label ?? attempt.origin ?? "";
    const added = route();
    preview.set(null);
    pairRequest.set(null);
    showToast(() => (added ? t("remote.route.added", { name }) : t("remote.pair.connected", { name })), { tone: "success" });
  });
  const busy = connect.busy;
  const back = () => {
    if (busy()) return;
    abandon();
    error.set(null);
  };
  const hint = () => {
    if (reviewing()) return t("remote.pair.deviceHint");
    return route() ? t("remote.route.hint") : t("remote.pair.linkHint");
  };
  const title = () => {
    if (reviewing()) return route() ? t("remote.route.confirmTitle") : t("remote.pair.confirmTitle");
    const target = route();
    return target ? t("remote.route.title", { name: target.name }) : t("remote.pair.title");
  };
  return (
    <Dialog
      testID="pair-dialog"
      open={pairRequest() !== null}
      title={title()}
      dismissLabel={t("common.cancel")}
      dismissTestID="pair-cancel"
      busy={busy()}
      onOpen={() => {}}
      onOpenChange={(open) => {
        if (!open && !busy()) pairRequest.set(null);
      }}
      actions={
        <If
          when={reviewing()}
          else={
            <Button
              variant="solid"
              label={t("remote.pair.continue")}
              busy={busy()}
              disabled={busy() || !canInspect()}
              onPress={() => void inspect()}
              testID="pair-continue"
            />
          }
        >
          <>
            <Button label={t("remote.pair.back")} disabled={busy()} onPress={back} testID="pair-back" />
            <Button
              variant="solid"
              label={route() ? t("remote.route.add") : t("remote.pair.connect")}
              busy={busy()}
              disabled={busy() || !preview()}
              onPress={() => void connect()}
              testID="pair-connect"
            />
          </>
        </If>
      }
    >
      <View class="gap-2">
        <If
          when={reviewing()}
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
          <>
            <If when={preview()}>
              {(attempt) => (
                <View testID="pair-preview" class="flex-row items-center gap-2 rounded-(--radius-row) bg-surface-1 px-2.5 py-2">
                  <Icon name="cloud" size={14} tone="3" />
                  <View class="min-w-0 flex-1">
                    <Txt weight="medium" lines={1} shrink>{attempt().label ?? attempt().origin ?? ""}</Txt>
                    <If when={attempt().origin}>
                      {(origin) => <Txt size="code" tone="3" lines={1} shrink>{origin()}</Txt>}
                    </If>
                  </View>
                </View>
              )}
            </If>
            <TextField
              testID="pair-device-name"
              label={t("remote.pair.deviceName")}
              placeholder={defaultDeviceName()}
              value={deviceName()}
              width="full"
              submitOnly
              onEdit={(value) => deviceName.set(value)}
              onCommit={() => { if (preview() && !busy()) void connect(); }}
            />
          </>
        </If>
        <StatusLine status={errorStatus(error(), { testID: "pair-error" })} hint={hint()} multiline />
      </View>
    </Dialog>
  );
}
