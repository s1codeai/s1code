import { resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { latest, task, watch } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { cancelPairing, cancelSshPreview, confirmPairing, previewPairing, previewSshPairing, sshHosts } from "../../store/environments";
import { remoteEnvironments } from "../../store/session";
import type { PairingPreview } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { ListItem } from "../../ui/ListItem";
import { callout } from "../../ui/styles";
import { Segmented } from "../../ui/Segmented";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { errorStatus, StatusLine } from "../../ui/Status";
import { defaultDeviceName, includesPairingCode, pairRequest, receivePairingLinks, sshAvailable } from "./actions";

type Preview = PairingPreview & { attemptId: string };

const SUGGESTED_HOSTS = 4;

const looksLikeSsh = (value: string) => /^ssh(:\/\/|\s)/i.test(value.trim());

export function PairDialogHost() {
  const address = signal("");
  const code = signal("");
  const user = signal("");
  const port = signal("");
  const method = signal<"pair" | "ssh">("pair");
  const deviceName = signal("");
  const preview = signal<Preview | null>(null);
  const checking = signal(false);
  const previewRequest = latest();
  const reviewing = () => checking() || !!preview();
  const error = signal<string | null>(null);
  const route = () => pairRequest()?.route;
  const hosts = resource(() => !!pairRequest() && method() === "ssh" && sshAvailable(), sshHosts);
  const ssh = () => sshAvailable() && (method() === "ssh" || looksLikeSsh(address()));
  const portError = () => ssh() && port().trim() !== "" &&
    (!/^\d+$/.test(port().trim()) || Number(port()) < 1 || Number(port()) > 65535);
  const resetForm = (next: "pair" | "ssh") => {
    method.set(next);
    address.set("");
    code.set("");
    user.set("");
    port.set("");
    error.set(null);
  };
  const suggested = () => {
    const typed = address().trim().toLowerCase();
    if (!ssh() || looksLikeSsh(address())) return [];
    const saved = new Set(remoteEnvironments().flatMap((env) => env.routes.filter((item) => item.network === "ssh").map((item) => item.origin)));
    return (hosts() ?? []).filter((host) => !saved.has(`ssh://${host}`) && host.toLowerCase().includes(typed) && host.toLowerCase() !== typed).slice(0, SUGGESTED_HOSTS);
  };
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
    if (checking() && sshAvailable()) cancelSshPreview();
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
    resetForm(request?.ssh ? "ssh" : "pair");
    if (request?.address) address.set(request.address);
    deviceName.set("");
    if (request?.incoming) void read(request.incoming);
  });
  const needsCode = () => !ssh() && !includesPairingCode(address());
  const canInspect = () => !portError() && address().trim() !== "" && (!needsCode() || code().trim() !== "");
  const expected = () => route()?.envId ?? pairRequest()?.expected;
  const inspect = () =>
    read(ssh() ? previewSshPairing(address(), user(), port(), expected()) : previewPairing(address(), needsCode() ? code() : undefined, expected()));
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
    preview.set(null);
    pairRequest.set(null);
  });
  const busy = connect.busy;
  const back = () => {
    if (busy()) return;
    abandon();
    error.set(null);
  };
  const hint = () => {
    if (checking() && ssh()) return t("remote.pair.sshChecking");
    if (!reviewing() && ssh()) return t("remote.pair.sshHint");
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
              <If when={sshAvailable()}>
                <Segmented<"pair" | "ssh">
                  fill
                  testID="pair-method"
                  label={t("remote.pair.method")}
                  value={method()}
                  options={[
                    { value: "pair", label: t("machines.addLink"), testID: "pair-method-link" },
                    { value: "ssh", label: t("machines.addSsh"), testID: "pair-method-ssh" },
                  ]}
                  onChange={resetForm}
                />
              </If>
              <TextField
                testID="pair-link"
                label={ssh() ? t("remote.pair.sshHost") : t("remote.pair.link")}
                placeholder={ssh() ? "me@server" : t("remote.pair.linkPlaceholder")}
                value={address()}
                masked={includesPairingCode(address())}
                mono
                width="full"
                autoFocus
                submitOnly
                onEdit={(value) => {
                  if (address().trim() !== value.trim()) code.set("");
                  address.set(value);
                  error.set(null);
                }}
                onCommit={() => {
                  if (canInspect()) void inspect();
                }}
              />
              <If when={suggested().length > 0}>
                <View testID="pair-ssh-hosts">
                  <Each of={suggested()} key={(host) => host}>
                    {(host) => (
                      <ListItem
                        label={host()}
                        edge="content"
                        icon="terminal"
                        onPress={() => {
                          address.set(host());
                          error.set(null);
                        }}
                      />
                    )}
                  </Each>
                </View>
              </If>
              <If when={ssh()}>
                <View class="flex-row items-center gap-2">
                  <View class="min-w-0 flex-1">
                    <TextField
                      testID="pair-ssh-user"
                      label={t("remote.ssh.user")}
                      placeholder={t("remote.ssh.user")}
                      value={user()}
                      mono
                      width="full"
                      submitOnly
                      onEdit={(value) => { user.set(value); error.set(null); }}
                      onCommit={() => { if (canInspect()) void inspect(); }}
                    />
                  </View>
                  <View class="w-30 shrink-0">
                    <TextField
                      testID="pair-ssh-port"
                      label={t("remote.ssh.port")}
                      placeholder={t("remote.ssh.port")}
                      value={port()}
                      mono
                      width="full"
                      submitOnly
                      onEdit={(value) => { port.set(value); error.set(null); }}
                      onCommit={() => { if (canInspect()) void inspect(); }}
                    />
                  </View>
                </View>
              </If>
              <If when={needsCode() && address().trim() !== ""}>
                <TextField
                  testID="pair-code"
                  label={t("remote.pair.code")}
                  placeholder={t("remote.pair.codePlaceholder")}
                  value={code()}
                  masked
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
                <View testID="pair-preview" class={`flex-row items-center gap-2 ${callout}`}>
                  <Icon name="cloud" size={16} tone="3" />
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
        <StatusLine status={errorStatus(portError() ? t("remote.ssh.portError") : error(), { testID: "pair-error" })} hint={hint()} multiline />
      </View>
    </Dialog>
  );
}
