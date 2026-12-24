import { resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { latest, task, watch } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { settingsOpen } from "../../shared/dialogs";
import { machineName } from "../../shared/names";
import { cancelPairing, cancelSshPreview, confirmPairing, hostAccess, previewPairing, previewSshPairing, sshHosts } from "../../store/environments";
import { environmentOf, LOCAL, localEnvironment, localOnline, remoteEnvironments } from "../../store/session";
import type { ComputerAccess, PairingPreview } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { ListItem } from "../../ui/ListItem";
import { callout } from "../../ui/styles";
import { Segmented } from "../../ui/Segmented";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { busyStatus, errorStatus, StatusLine } from "../../ui/Status";
import { defaultDeviceName, includesPairingCode, pairRequest, receivePairingLinks, sshAvailable } from "./actions";
import { finishComputerSetup } from "../welcome/visit";
import { openMachine } from "../settings/navigation";
import { pairedNotice } from "../../shared/notices";
import { localEnvironmentAvailable } from "./LocalEnvironment";
import { refreshAccess } from "./Access";
import { openSharingSettings } from "./ComputerInvite";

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
  const partial = signal<{ id: string; returnRequested: boolean } | null>(null);
  const computer = () => preview()?.computer === true;
  const canHost = () => computer() && localEnvironmentAvailable() && localOnline() && !route();
  const local = resource(() => canHost() && preview()?.attemptId, () => hostAccess(LOCAL));
  const access = (): ComputerAccess => {
    const plan = local();
    if (!canHost() || !plan || plan.error || local.loading()) return "oneWay";
    if (plan.computerOrigin) return "both";
    return plan.tailnetAccess != null ? "enableTailnet" : "oneWay";
  };
  const route = () => pairRequest()?.route;
  const hosts = resource(() => !!pairRequest() && method() === "ssh" && sshAvailable(), sshHosts);
  const ssh = () => sshAvailable() && (method() === "ssh" || looksLikeSsh(address()));
  const portError = () => ssh() && port().trim() !== "" &&
    (!/^\d+$/.test(port().trim()) || Number(port()) < 1 || Number(port()) > 65535);
  const resetForm = (next: "pair" | "ssh") => {
    partial.set(null);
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
    if (localEnvironmentAvailable()) deviceName.set(localEnvironment()?.advertisedLabel || defaultDeviceName());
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
  const oneWay = signal(false);
  const connect = task(async (choice: ComputerAccess = "oneWay") => {
    const attempt = preview();
    if (!attempt) return;
    oneWay.set(choice === "oneWay" && access() !== "oneWay");
    error.set(null);
    const result = await confirmPairing(attempt.attemptId, deviceName().trim() || defaultDeviceName(), choice).catch(() => null);
    if (attempt.computer) refreshAccess();
    if (preview() !== attempt) return;
    if (!result) return error.set(failureText(null));
    if (!result.ok && !result.id) {
      if (result.code === "pairingExpired") preview.set(null);
      error.set(failureText(result.code));
      return;
    }
    finishComputerSetup();
    if (settingsOpen() && result.id) openMachine(result.id);
    if (!result.ok && result.id) {
      partial.set({ id: result.id, returnRequested: choice !== "oneWay" });
      if (choice === "oneWay") return error.set(t("machines.noticeMissing"));
      const interrupted = result.code === "disconnected" || result.code === "permissionExpired" || result.code === "pairingExpired";
      if (interrupted) return error.set(t("machines.returnInterrupted"));
      const reason = result.code === "remoteEndpointUnavailable" ? "" : " " + failureText(result.code);
      error.set(t("machines.checkReturn") + reason);
      return;
    }
    const env = result.id;
    if (choice !== "oneWay" && env) pairedNotice(attempt.label ?? t("env.remote"), settingsOpen() ? undefined : () => openMachine(env));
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
    if (busy() && !computer()) return t("connection.connecting");
    if (computer()) {
      if (access() === "enableTailnet") return t("machines.shareToReturn");
      if (access() === "both") return t("machines.allowBoth", { name: preview()?.label ?? t("env.remote") });
      return localEnvironmentAvailable() ? t("machines.onlyHere") : t("machines.needDesktop");
    }
    if (!reviewing() && ssh()) return t("remote.pair.sshHint");
    if (reviewing()) return t("remote.pair.deviceHint");
    return route() ? t("remote.route.hint") : t("remote.pair.linkHint");
  };
  const status = () => {
    const issue = portError() ? t("remote.ssh.portError") : error();
    if (issue) return errorStatus(issue, { testID: "pair-error" });
    if (checking()) return busyStatus(ssh() ? t("remote.pair.sshChecking") : t("remote.pair.checking"), { testID: "pair-checking" });
    if (canHost() && local.loading()) return busyStatus(t("machines.preparing"));
    return null;
  };
  const title = () => {
    if (partial()) return t("machines.connectedOneWay");
    if (computer()) return t("machines.confirmBoth");
    if (reviewing()) return route() ? t("remote.route.confirmTitle") : t("remote.pair.confirmTitle");
    const id = pairRequest()?.expected;
    const saved = id && environmentOf(id);
    if (saved) return t("remote.pair.againTitle", { name: machineName(saved) });
    const target = route();
    return target ? t("remote.route.title", { name: target.name }) : t("remote.pair.title");
  };
  const computerIcon = () => {
    if (!computer()) return undefined;
    return access() === "oneWay" ? "arrow-right" : "laptop";
  };
  const action = () => {
    if (access() !== "oneWay") return t("machines.connectBoth");
    if (computer()) return t("machines.justHere");
    return route() ? t("remote.route.add") : t("remote.pair.connect");
  };
  return (
    <Dialog
      testID="pair-dialog"
      open={pairRequest() !== null}
      title={title()}
      titleLines={2}
      dismissLabel={partial() ? t("common.close") : t("common.cancel")}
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
          <If when={!partial()} else={
            <If when={partial()?.returnRequested ? partial()?.id : null}>
              {(id) => <>
                <If when={localEnvironmentAvailable() && localOnline()}>
                  <Button label={t("machines.openSharing")} testID="pair-open-sharing"
                    onPress={() => { pairRequest.set(null); openSharingSettings(); }} />
                </If>
                <Button variant="solid" label={t("machines.newInvitation")} testID="pair-new-invitation"
                  onPress={() => pairRequest.set({ expected: id() })} />
              </>}
            </If>
          }>
            <Button label={t("remote.pair.back")} disabled={busy()} onPress={back} testID="pair-back" />
            <If when={computer() && access() !== "oneWay"}>
              <Button icon="arrow-right" label={t("machines.justHere")} busy={busy() && oneWay()} steady={busy() && oneWay()}
                disabled={busy()} onPress={() => void connect()} testID="pair-just-here" />
            </If>
            <Button
              variant="solid"
              label={action()}
              icon={computerIcon()}
              busy={busy() && !oneWay()}
              steady={busy() && !oneWay()}
              disabled={busy() || !preview() || (canHost() && local.loading())}
              onPress={() => void connect(access())}
              testID="pair-connect"
            />
          </If>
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
            <If when={!partial()}>
              <If when={computer()}><Txt tone="3" size="small">{t("machines.deviceLabel")}</Txt></If>
              <TextField
                testID="pair-device-name"
                label={computer() ? t("machines.deviceLabel") : t("remote.pair.deviceName")}
                placeholder={defaultDeviceName()}
                value={deviceName()}
                width="full"
                submitOnly
                disabled={busy()}
                onEdit={(value) => deviceName.set(value)}
                onCommit={() => { if (preview() && !busy() && !computer()) void connect(); }}
              />
            </If>
          </>
        </If>
        <StatusLine status={status()} hint={hint()} multiline />
      </View>
    </Dialog>
  );
}
