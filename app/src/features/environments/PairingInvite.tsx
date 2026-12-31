import { computed, Image, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatWholeSeconds } from "../../i18n/format";
import { latest, task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { windowFocused } from "../../lib/windowFocus";
import { CopyButton } from "../../shared/CopyButton";
import { failureText } from "../../shared/failures";
import { createPairingLink, hostAccess } from "../../store/environments";
import type { EndpointState, IssuedPairingLink, PairingChoices, PairingEndpointView } from "../../store/types";
import { Button } from "../../ui/Button";
import { corner } from "../../ui/control";
import { Dialog } from "../../ui/Dialog";
import { Chevron } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { errorStatus, StatusLine } from "../../ui/Status";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { pairingPermissions, PermissionPicker } from "./PairingPermissions";

export const endpointStates: Record<EndpointState, () => string> = {
  ready: () => t("sharing.endpoint.ready"),
  httpsPending: () => t("sharing.endpoint.httpsPending"),
  loopback: () => t("sharing.endpoint.loopback"),
};

export function EndpointShare(props: { endpoint: PairingEndpointView; code: string | null | undefined; first: boolean; primary?: boolean }) {
  const showQr = signal(props.first);
  return (
    <View testID="sharing-issued-endpoint" class="gap-1.5 py-1">
      <View class="flex-row flex-wrap items-center gap-2">
        <View class="min-w-0 flex-1">
          <Txt size="code" tone="1" lines={1} shrink>{props.endpoint.origin}</Txt>
          <Txt size="small" tone={props.endpoint.state === "ready" ? "3" : "warning"}>{endpointStates[props.endpoint.state]()}</Txt>
        </View>
        <CopyButton variant={props.primary ? "solid" : undefined} label={t("sharing.copyLink")} text={() => props.endpoint.link} testID="sharing-copy-link" />
        <If when={props.code}>
          {(code) => <CopyButton label={t("sharing.copyCode")} text={code} testID="sharing-copy-code" />}
        </If>
        <If when={props.endpoint.qrSvg}>
          <Button label={showQr() ? t("sharing.hideQr") : t("sharing.showQr")} labels={[t("sharing.hideQr"), t("sharing.showQr")]} onPress={() => showQr.set(!showQr())} testID="sharing-show-qr" />
        </If>
      </View>
      <If when={showQr() ? props.endpoint.qrSvg : undefined}>
        {(svg) => (
          <View class="items-start">
            <Image
              testID="sharing-qr"
              src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg())}`}
              accessibilityLabel={t("sharing.qrLabel")}
              class={`size-42 bg-white p-2 ${corner.box}`}
            />
          </View>
        )}
      </If>
    </View>
  );
}

export function OtherEndpoints(props: { endpoints: PairingEndpointView[]; code: string | null | undefined }) {
  const open = signal(false);
  return (
    <View class="gap-1">
      <Pressable shape="chip" label={t("sharing.otherAddresses")} expanded={open()} onPress={() => open.update((value) => !value)} testID="sharing-other-addresses">
        <View class="flex-row items-center gap-1">
          <Txt size="small" tone="3">{t("sharing.otherAddresses")}</Txt>
          <Chevron open={open()} size={14} tone="3" />
        </View>
      </Pressable>
      <If when={open()}>
        <Each of={props.endpoints} key={(endpoint) => endpoint.origin}>
          {(endpoint) => <EndpointShare endpoint={endpoint()} code={props.code} first={false} />}
        </Each>
      </If>
    </View>
  );
}

export function linkClock(expires: () => number) {
  const time = signal(Date.now());
  const tick = pending();
  watch(expires, (deadline) => {
    const update = () => {
      const now = Date.now();
      time.set(now);
      if (deadline > now) tick.after(Math.min(1000, deadline - now), update);
    };
    update();
    return tick.cancel;
  });
  return time;
}

export function followInvite(envId: string, pendingId: () => string | undefined, refresh: () => void) {
  const unavailable = signal(false);
  const problem = signal<string | null>(null);
  const current = latest();
  const timer = pending();
  watch(pendingId, () => {
    unavailable.set(false);
    problem.set(null);
  });
  watch(computed(() => windowFocused() && !unavailable() ? pendingId() : undefined), (id) => {
    if (!id) return;
    const live = current();
    const check = async () => {
      const snapshot = await hostAccess(envId).catch(() => null);
      if (!live()) return;
      if (snapshot && !snapshot.error && !snapshot.links.some((entry) => entry.id === id)) {
        unavailable.set(true);
        refresh();
        return;
      }
      problem.set(snapshot && !snapshot.error ? null : failureText(snapshot?.error));
      timer.after(problem() ? 10000 : 3000, () => void check());
    };
    timer.after(3000, () => void check());
    return () => { current(); timer.cancel(); };
  });
  return { unavailable, problem };
}

export function CreateLinkDialog(props: { envId: string; name: string; choices: PairingChoices; refresh: () => void; onClose: () => void }) {
  const label = signal("");
  const grant = pairingPermissions(props.choices);
  const error = signal<string | null>(null);
  const link = signal<IssuedPairingLink | null>(null);
  const now = linkClock(() => link()?.expiresAt ?? 0);
  const remaining = () => (link()?.expiresAt ?? 0) - now();
  const expired = () => link()?.expiresAt != null && remaining() <= 0;
  const { unavailable, problem } = followInvite(props.envId, () => expired() ? undefined : link()?.id ?? undefined, props.refresh);
  const retry = () => expired() && !unavailable();
  const create = task(async () => {
    if (!grant.selected().length || (link() && !retry())) return;
    error.set(null);
    try {
      const issuedLink = await createPairingLink(props.envId, {
        label: label().trim() || null,
        ...grant.options(),
        ttlSeconds: null,
        tailscale: false,
      });
      if (issuedLink.error) error.set(failureText(issuedLink.error));
      else {
        link.set(issuedLink);
        props.refresh();
      }
    } catch {
      error.set(failureText(null));
    }
  });
  return (
    <Dialog
      testID="sharing-create-dialog"
      open
      busy={create.busy()}
      sticky={link() !== null}
      title={t("sharing.createTitle", { name: props.name })} titleLines={2}
      dismissLabel={link() === null ? t("common.cancel") : t("common.close")}
      dismissTestID={link() === null ? "sharing-create-cancel" : "sharing-create-close"}
      onSubmit={() => void create()}
      onOpenChange={(open) => {
        if (!open) props.onClose();
      }}
      status={<StatusLine status={errorStatus(error() ?? problem(), { testID: "sharing-create-error" })} />}
      actions={
        <If when={link() === null || retry()}>
          <Button variant="solid" icon="plus" label={expired() ? t("sharing.createAgain") : t("sharing.create")} labels={[t("sharing.createAgain"), t("sharing.create")]} busy={create.busy()} disabled={create.busy() || !grant.selected().length}
            onPress={() => void create()} testID="sharing-create-link" />
        </If>
      }
    >
      <If when={link()} else={
        <View class="gap-3">
          <Txt size="small" tone="2">{t("sharing.oneWay", { name: props.name })}</Txt>
          <View class="gap-1">
            <Txt size="small" tone="3">{t("sharing.label")}</Txt>
            <TextField
              testID="sharing-label"
              label={t("sharing.label")}
              placeholder={t("sharing.labelPlaceholder")} disabled={create.busy()}
              value={label()}
              width="full"
              onEdit={(value) => label.set(value)}
            />
          </View>
          <PermissionPicker name={props.name} grant={grant} disabled={create.busy()} />
        </View>
      }>
        {(issuedLink) => (
          <If when={!expired() && !unavailable()} else={
            <Txt testID={unavailable() ? "sharing-issued-inactive" : "sharing-issued-expired"} tone="warning">
              {unavailable() ? t("sharing.inactive") : t("sharing.expired")}
            </Txt>
          }>
            <View testID="sharing-issued" class="gap-1">
              <Txt size="small" tone="3">
                {issuedLink().expiresAt ? t("sharing.expiresIn", { duration: formatWholeSeconds(Math.max(1000, remaining())) }) : t("sharing.issued")}
              </Txt>
              <If when={issuedLink().endpoints[0]}>
                {(endpoint) => <EndpointShare endpoint={endpoint()} code={issuedLink().code} first />}
              </If>
              <If when={issuedLink().endpoints.every((endpoint) => endpoint.state === "loopback")}>
                <Txt size="small" tone="warning" testID="sharing-only-local">{t("sharing.onlyThisMachine")}</Txt>
              </If>
              <If when={issuedLink().endpoints.length > 1}>
                <OtherEndpoints endpoints={issuedLink().endpoints.slice(1)} code={issuedLink().code} />
              </If>
              <If when={issuedLink().tailnetReason}>
                {(reason) => <Txt size="small" tone="warning">{reason()}</Txt>}
              </If>
            </View>
          </If>
        )}
      </If>
    </Dialog>
  );
}
