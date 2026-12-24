import { computed, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatClock, joinDots } from "../../i18n/format";
import { task, watch } from "../../lib/reactive";
import { forMachines, peerHealth, peerKey, type PeerDirection, type PeerLists } from "./map/peerLines";
import { confirmAndRun } from "../../shared/confirm";
import { failureText } from "../../shared/failures";
import { environmentName } from "../../shared/names";
import { linkPeer, linkPeerWithCode, pairThroughPeer, previewPeer, unlinkPeer } from "../../store/environments";
import { environments, hasPermission } from "../../store/session";
import type { EnvironmentView, LinkRequestView, PeerAccess, PeerChoiceView, PeerLinkView, PeerOutcome, PeerProblem, PeerStatus } from "../../store/types";
import { Button } from "../../ui/Button";
import { Checkbox } from "../../ui/Checkbox";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { Select } from "../../ui/Select";
import { AddRow, SettingGroup, SettingRow } from "../../ui/Setting";
import { busyStatus, errorStatus, StatusLine, warningStatus } from "../../ui/Status";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { pairRequest, defaultDeviceName, includesPairingCode, retry, toggleEnabled } from "./actions";
import { corner } from "../../ui/control";
import { Target, settingText } from "../settings/rows";

export const peerRow = settingText("peer.title", { aliases: ["peer.add"], keywords: ["link", "peer", "agent", "双向", "回连"] });

export const accessLabels: Record<PeerAccess, () => string> = {
  readOnly: () => t("sharing.access.readOnly"),
  approvalRequired: () => t("permission.askEveryTime"),
  autoAcceptEdits: () => t("permission.autoEdit"),
  auto: () => t("permission.auto"),
  fullAccess: () => t("permission.fullAccess"),
};

const accessHint: Record<PeerAccess, () => string> = {
  readOnly: () => t("peer.readHint"),
  approvalRequired: () => t("permission.askEveryTimeHint"),
  autoAcceptEdits: () => t("permission.autoEditHint"),
  auto: () => t("permission.autoHint"),
  fullAccess: () => t("peer.fullHint"),
};

export const statuses: Record<PeerStatus, () => string> = {
  reachable: () => t("peer.reachable"),
  unreachable: () => t("peer.unreachable"),
  expired: () => t("peer.expired"),
};

export const problems: Record<PeerProblem, () => string> = {
  noAddress: () => t("peer.noAddress"),
  offline: () => t("peer.offline"),
  incompatible: () => t("peer.incompatible"),
  noPermission: () => t("peer.noPermission"),
  alreadyLinked: () => t("peer.exists"),
  sameMachine: () => t("peer.self"),
  wrongEnvironment: () => t("peer.wrong"),
  threadMissing: () => t("peer.threadMissing"),
  refused: () => t("peer.refused"),
  storage: () => t("peer.storage"),
  unknown: () => t("peer.unknown"),
};

export function peerDescription(link: PeerLinkView, now: number, withDate = false) {
  const health = peerHealth(link, now);
  const status = () => {
    switch (health.kind) {
      case "expired": return statuses.expired();
      case "failing": return problems[health.detail]();
      case "unreachable": return health.detail && health.detail !== "offline" ? problems[health.detail]() : statuses.unreachable();
      case "reachable":
        if (health.days === null) return statuses.reachable();
        return health.days === 1 ? t("peer.expiresToday") : t("peer.expiresSoon", { days: health.days });
    }
  };
  const date = withDate && health.kind !== "expired" ? t("peer.expires", { date: formatClock(link.expiresAt, "24h", now) }) : "";
  return joinDots([status(), accessLabels[link.access](), date].filter(Boolean));
}

const MANUAL = "manual";
const levels: PeerAccess[] = ["readOnly", "approvalRequired", "autoAcceptEdits", "auto", "fullAccess"];

type LinkDialogProps = {
  env: EnvironmentView;
  links: PeerLinkView[];
  initial?: string;
  indirect?: PeerDirection;
  close: () => void;
  request?: LinkRequestView;
  linked: (notice: string | null, id: string) => void;
};

function useCandidates(source: () => string, others: () => EnvironmentView[], access: () => PeerAccess, renew: boolean) {
  const hosts = computed(() => others().map((item) => [item.envId, item.connection, item.enabled, item.permissions?.accessWrite, item.activeRoute].join("/")).join(","));
  return resource(() => ({ source: source(), hosts: hosts(), access: access() }),
    (request) => previewPeer(request.source, others().map((item) => item.envId), request.access, renew));
}

export function LinkDialog(props: LinkDialogProps) {
  const source = () => props.env.envId;
  const saved = () => environments().filter((item) => item.envId !== source());
  const initial = () => props.links.find((item) => peerKey(item) === props.initial);
  const first = () => {
    if (props.initial) return props.initial;
    if (props.request?.address) return MANUAL;
    const hint = props.request?.hint?.trim().toLowerCase();
    const matches = hint ? saved().filter((item) => environmentName(item).toLowerCase().includes(hint)) : [];
    if (matches.length === 1 && matches[0]) return matches[0].envId;
    return saved().length || props.links.length ? "" : MANUAL;
  };
  const selected = signal(first());
  const prior = () => props.links.find((link) => peerKey(link) === selected());
  const existing = () => props.request && prior()?.status !== "expired" ? prior() : undefined;
  const renewing = () => !props.request && !!prior();
  const manual = () => selected() === MANUAL;
  const access = signal<PeerAccess>(initial()?.access ?? props.request?.access ?? "approvalRequired");
  const back = signal(false);
  const address = signal(props.request?.address ?? initial()?.urls[0] ?? props.indirect?.link.urls[0] ?? "");
  const code = signal("");
  const paste = signal(false);
  const fullLink = () => includesPairingCode(address());
  const error = signal<PeerProblem | null>(null);
  const preview = useCandidates(source, saved, access, !props.request);
  const candidates = () => preview()?.choices ?? [];
  const checked = () => !manual() && !preview.loading() ? candidates().find((choice) => choice.envId === selected()) : undefined;
  const target = () => saved().find((item) => item.envId === selected());
  const indirect = () => props.indirect?.target === selected() ? props.indirect : undefined;
  const offline = () => {
    const env = target();
    return env && !existing() && env.connection !== "online" ? env : undefined;
  };
  const forward = (): PeerProblem | null => {
    if (existing() || manual() || !selected() || preview.loading()) return null;
    const issue = preview()?.error;
    if (issue) return issue;
    const route = checked();
    if (route) return route.forward ?? null;
    return prior() || indirect() ? "noAddress" : "offline";
  };
  const canPaste = () => !existing() && !!selected() && !manual() && !preview.loading() && !preview()?.error && forward() !== "alreadyLinked";
  const pasting = () => manual() || (canPaste() && (paste() || (!!forward() && !offline())));
  const canReturn = () => !props.request && !!checked() && !pasting() && !forward() && !checked()?.back && !checked()?.via;
  const names = () => ({
    source: environmentName(props.env),
    target: target() ? environmentName(target()) : checked()?.label || prior()?.label || indirect()?.link.label || t("env.remote"),
  });
  const canLink = () => pasting()
    ? !!address().trim() && (fullLink() || !!code().trim())
    : !!existing() || (!!checked() && !forward());
  const reset = (next: string) => {
    selected.set(next);
    paste.set(false);
    access.set(prior()?.access ?? props.request?.access ?? "approvalRequired");
    address.set(prior()?.urls[0] ?? indirect()?.link.urls[0] ?? "");
    code.set("");
    error.set(null);
  };
  watch(() => [selected(), access(), canReturn()], () => {
    back.set(false);
    error.set(null);
  });
  const submit = task(async () => {
    if (!canLink()) return;
    error.set(null);
    const current = existing();
    if (current) return props.linked(null, current.envId);
    const result = await (pasting()
      ? linkPeerWithCode(source(), address().trim(), fullLink() ? "" : code(), access(), manual() ? null : selected(), renewing())
      : linkPeer(source(), selected(), access(), back() && canReturn(), checked()?.via, renewing())).catch(() => null);
    if (!result?.environmentId || result.error) return error.set(result?.error ?? "unknown");
    code.set("");
    address.set("");
    props.linked(result.returnError ? t("peer.partial", { ...names(), reason: problems[result.returnError]() }) : null, result.environmentId);
  });
  const status = () => {
    const issue = error() ?? (!pasting() ? forward() : null);
    if (issue && (error() || !offline())) return errorStatus(problems[issue](), { testID: "peer-link-error" });
    return !manual() && preview.loading() ? busyStatus(t("peer.checking")) : null;
  };
  const options = () => {
    const direct = saved().map((item) => ({ value: item.envId, label: environmentName(item) }));
    const extra = candidates().filter((route) => route.via && !direct.some((item) => item.value === route.envId))
      .map((route) => ({ value: route.envId, label: route.label }));
    const known = [...direct, ...extra];
    if (props.indirect && !known.some((item) => item.value === props.indirect?.target)) {
      known.push({ value: props.indirect.target, label: props.indirect.link.label });
    }
    for (const link of props.links) {
      if (!known.some((item) => item.value === peerKey(link))) known.push({ value: peerKey(link), label: link.label });
    }
    if (props.request && props.initial && !known.some((item) => item.value === props.initial)) {
      known.push({ value: props.initial, label: props.request.hint || props.initial });
    }
    return [
      ...(!selected() ? [{ value: "", label: t("peer.choose"), disabled: true }] : []),
      ...known.map((item) => {
        const route = candidates().find((choice) => choice.envId === item.value);
        const via = saved().find((machine) => machine.envId === route?.via);
        const blocked = route?.forward === "offline" ? t("connection.offlineShort") : undefined;
        const detailIssue = blocked ?? (route?.forward ? problems[route.forward]() : undefined);
        const detail = via ? t("peer.via", { name: environmentName(via) }) : detailIssue;
        return { ...item, disabled: !props.request && route?.forward === "alreadyLinked", detail };
      }),
      { value: MANUAL, label: t("peer.anotherAddress") },
    ];
  };
  const confirmLabel = () => {
    if (existing()) return t("peer.useExisting");
    if (renewing() && !back()) return t("peer.renew");
    return back() && canReturn() ? t("peer.both") : t("peer.link");
  };
  const instructions = () => {
    if (back() && canReturn()) return t("peer.bothHint", names());
    if (renewing()) return t("peer.renewHint", names());
    if (!selected() || manual()) return t("peer.explain");
    return t("peer.direction", names());
  };
  return (
    <Dialog open title={selected() && !manual() ? t("peer.linkTo", names()) : t("peer.dialog", { name: environmentName(props.env) })} titleLines={2} testID="peer-dialog"
      dismissLabel={t("common.cancel")} dismissTestID="peer-cancel" busy={submit.busy()} onSubmit={() => void submit()}
      onOpenChange={(open) => { if (!open) props.close(); }}
      actions={<Button variant="solid" testID="peer-confirm" busy={submit.busy()} disabled={submit.busy() || !canLink()}
        label={confirmLabel()} onPress={() => void submit()} />}>
      <Txt size="small" tone="2">{instructions()}</Txt>
      <View class="gap-1">
        <Txt size="small" weight="medium">{t("peer.destination")}</Txt>
        <Select testID="peer-target" label={t("peer.destination")} value={selected()} fill
          disabled={submit.busy()} options={options()} onChange={reset} />
      </View>
      <If when={!pasting() ? offline() : undefined}>
        {(env) => <View class={`flex-row flex-wrap items-center gap-2 border border-warning/25 bg-warning/10 p-3 ${corner.box}`} testID="peer-offline">
          <View class="min-w-35 flex-1 gap-1">
            <Txt tone="warning" weight="medium">{t("peer.offlineTitle", { name: environmentName(env()) })}</Txt>
            <Txt size="small" tone="warning">{t("peer.offlineHelp")}</Txt>
          </View>
          <Button variant="outline" label={env().enabled ? t("remote.retry") : t("settings.env.local.turnOn")} testID="peer-reconnect"
            disabled={submit.busy()} onPress={() => env().enabled ? retry(env()) : toggleEnabled(env())} />
        </View>}
      </If>
      <If when={canPaste() && (!forward() || offline())}>
        <View class="items-start">
          <Button label={paste() ? t("peer.automatic") : t("peer.paste")} testID="peer-paste" disabled={submit.busy()}
            onPress={() => { paste.set(!paste()); code.set(""); address.set(prior()?.urls[0] ?? ""); error.set(null); }} />
        </View>
      </If>
      <If when={existing()} else={<AccessPicker access={access()} change={access.set} busy={submit.busy()} full />}>
        {(link) => <SettingRow dense title={t("composer.permission")} description={accessLabels[link().access]()} />}
      </If>
      <If when={pasting()} else={
        <If when={selected() && !manual() && !existing() && !forward()}>
          <View class="gap-1">
            <If when={checked()?.via}>{(via) => <Txt size="small" tone="3">
              {t("peer.via", { name: environmentName(saved().find((item) => item.envId === via())) })}
            </Txt>}</If>
            <If when={checked()?.urls[0]}>{(url) => <Txt size="code" tone="3" lines={1} shrink>{url()}</Txt>}</If>
          </View>
        </If>
      }>
        <If when={forward() !== "noAddress" ? forward() : null}>{(reason) => <Txt size="small" tone="3">{problems[reason()]()}</Txt>}</If>
        <TextField testID="peer-address" width="full" label={t("remote.pair.link")} placeholder={t("remote.pair.linkPlaceholder")}
          autoFocus masked={fullLink()} value={address()} disabled={submit.busy()}
          onEdit={(next) => { if (address().trim() !== next.trim()) code.set(""); address.set(next); error.set(null); }} />
        <If when={!fullLink()}>
          <TextField testID="peer-code" width="full" masked label={t("remote.pair.code")} placeholder={t("remote.pair.codePlaceholder")}
            value={code()} disabled={submit.busy()} onEdit={(next) => { code.set(next); error.set(null); }} />
        </If>
      </If>
      <If when={canReturn()}>
        <Checkbox checked={back()} label={t("peer.return", names())} disabled={submit.busy()} onChange={back.set} testID="peer-return">
          <Txt size="small" shrink>{t("peer.return", names())}</Txt>
        </Checkbox>
      </If>
      <If when={!props.request && !forward() && !pasting() && checked()?.back && checked()?.back !== "alreadyLinked" ? checked()?.back : null}>
        {(reason) => <Txt size="small" tone="3">{t("peer.returnBlocked", { ...names(), reason: problems[reason()]() })}</Txt>}
      </If>
      <StatusLine status={status()} hint={pasting() ? t("peer.manualHint") : accessHint[existing()?.access ?? access()]()} multiline />
    </Dialog>
  );
}

function AccessPicker(props: { access: PeerAccess; change: (access: PeerAccess) => void; busy: boolean; full?: boolean }) {
  const picker = () => (
      <Select testID="peer-access" label={t("peer.accessHere")} value={props.access} disabled={props.busy} fill={props.full}
        options={levels.map((level) => ({ value: level, label: accessLabels[level](), description: accessHint[level]() }))}
        onChange={props.change} />
  );
  return (
    <If when={props.full} else={<SettingRow dense title={t("composer.permission")}>{picker()}</SettingRow>}>
      <View class="gap-1"><Txt size="small" weight="medium">{t("peer.accessHere")}</Txt>{picker()}</View>
    </If>
  );
}

function batchDetail(choice: PeerChoiceView, result: PeerOutcome | undefined): string | undefined {
  if (result?.error) return problems[result.error]();
  if (result?.returnError) return t("peer.batchPartial", { reason: problems[result.returnError]() });
  if (result) return t("peer.batchLinked");
  if (choice.forward) return problems[choice.forward]();
  if (choice.back === "alreadyLinked") return t("peer.hasReturn");
  if (choice.back) return t("peer.noReturn", { reason: problems[choice.back]() });
  return choice.urls[0];
}

export function BatchDialog(props: { env: EnvironmentView; initial?: string[]; close: () => void; refresh: () => void }) {
  const source = () => props.env.envId;
  const others = () => environments().filter((item) => item.envId !== source());
  const selected = signal(new Set<string>(props.initial));
  const access = signal<PeerAccess>("approvalRequired");
  const back = signal(false);
  const results = signal(new Map<string, PeerOutcome>());
  const preview = useCandidates(source, others, access, false);
  const choices = () => (preview()?.choices ?? []).filter((entry) => !entry.via);
  const completed = (id: string) => results().has(id) && !results().get(id)?.error;
  const chosen = () => choices().filter((item) => !item.forward && !completed(item.envId) && selected().has(item.envId));
  const returning = () => chosen().filter((item) => !item.back);
  const label = (item: PeerChoiceView) => {
    const known = others().find((e) => e.envId === item.envId);
    return known ? environmentName(known) : item.label;
  };
  const toggle = (id: string, on: boolean) => {
    const next = new Set(selected());
    if (on) next.add(id);
    else next.delete(id);
    selected.set(next);
    back.set(false);
  };
  const submit = task(async () => {
    if (preview.loading() || preview()?.error) return;
    const queue = chosen();
    const withReturn = back();
    await forMachines(queue, async (item) => {
      const result: PeerOutcome = await linkPeer(source(), item.envId, access(), withReturn && !item.back)
        .catch(() => ({ error: "unknown" as const, returnError: null, environmentId: null }));
      results.set(new Map(results()).set(item.envId, result));
      if (!result.error) toggle(item.envId, false);
    });
    if ([...results().keys()].some(completed)) props.refresh();
  });
  const summary = () => {
    const counts = results();
    const linked = [...counts.keys()].filter(completed).length;
    return counts.size ? t("peer.batchSummary", { linked, total: counts.size }) : accessHint[access()]();
  };
  const status = () => {
    const error = preview()?.error;
    if (error) return errorStatus(problems[error]());
    return preview.loading() ? busyStatus(t("peer.checking")) : null;
  };
  return (
    <Dialog open testID="peer-batch-dialog" title={t("peer.batchTitle", { name: environmentName(props.env) })}
      busy={submit.busy()} dismissLabel={results().size ? t("common.done") : t("common.cancel")} dismissTestID="peer-batch-close"
      onOpenChange={(open) => { if (!open) props.close(); }}
      actions={<Button variant="solid" label={t("peer.batchConfirm", { count: chosen().length })} testID="peer-batch-confirm"
        disabled={submit.busy() || preview.loading() || !chosen().length} busy={submit.busy()} onPress={() => void submit()} />}>
      <Txt tone="2" size="small">{t("peer.batchHint")}</Txt>
      <SettingGroup>
        <AccessPicker access={access()} busy={submit.busy()} change={(value) => { access.set(value); back.set(false); }} />
      </SettingGroup>
      <SettingGroup>
        <Each of={choices()} key={(item) => item.envId}>
          {(item) => (
            <SettingRow dense title={label(item())}
              detail={<Txt tone="3" size="small">{batchDetail(item(), results().get(item().envId))}</Txt>}>
              <Checkbox checked={selected().has(item().envId) && !item().forward} label={label(item())}
                disabled={submit.busy() || preview.loading() || !!item().forward || completed(item().envId)}
                testID={`peer-batch-pick-${item().envId}`} onChange={(on) => toggle(item().envId, on)} />
            </SettingRow>
          )}
        </Each>
      </SettingGroup>
      <If when={returning().length > 0}>
        <Checkbox checked={back()} label={t("peer.batchBack", { count: returning().length })}
          testID="peer-batch-back" disabled={submit.busy()} onChange={back.set}>
          <Txt size="small" shrink>{t("peer.batchBack", { count: returning().length })}</Txt>
        </Checkbox>
      </If>
      <StatusLine status={status()} hint={summary()} multiline />
    </Dialog>
  );
}

export function removeLink(env: EnvironmentView, link: PeerLinkView, linked: (message: string | null) => void) {
  return confirmAndRun({
    title: t("peer.removeTitle", { name: link.label }),
    body: t("peer.removeHint", { source: environmentName(env), target: link.label }),
    target: { icon: "laptop", name: link.label }, action: t("peer.remove"), destructive: true,
  }, async () => {
    const result = await unlinkPeer(env.envId, link.envId);
    if (result.error) return { ok: false, code: result.error };
    linked(result.endedThere ? null : t("peer.onlyHere", { name: link.label }));
    return { ok: true };
  });
}

export function addLinkedMachine(source: string, target: string) {
  pairRequest.set({ incoming: pairThroughPeer(source, target, defaultDeviceName()) });
}

export function LinkedMachines(props: { env: EnvironmentView; directory: PeerLists; refresh: () => void }) {
  const source = () => props.env.envId;
  const permitted = () => hasPermission(source(), "accessWrite");
  const data = () => props.directory.read(source());
  const links = () => data()?.links ?? [];
  const editing = signal<string | null>(null);
  const batch = signal(false);
  const notice = signal<string | null>(null);
  const linked = (message: string | null) => {
    editing.set(null);
    notice.set(message);
    props.refresh();
  };
  const feedback = () => {
    if (data()?.error) return errorStatus(failureText(data()?.error));
    const message = notice();
    return message ? warningStatus(message) : null;
  };
  watch(source, () => { editing.set(null); notice.set(null); batch.set(false); });
  return (
    <If when={data()?.supported && hasPermission(source(), "accessRead")}>
      <Target entry={peerRow}>
        <SettingGroup testID="peer-group" label={peerRow.label()} trailing={
          <Button label={t("connect.refresh")} testID="peer-refresh" disabled={props.directory.loading()} onPress={props.refresh} />
        }>
          <SettingRow title={t("peer.description", { name: environmentName(props.env) })} dense
            status={feedback()} />
          <Each of={props.directory.ordered(links())} key={(link) => link.envId}>
            {(link) => (
              <SettingRow testID={`peer-row-${link().envId}`} title={link().label} leading={<Icon name="laptop" size={16} tone={props.directory.warning(link()) ? "warning" : "3"} />}
                description={peerDescription(link(), props.directory.now(), true)}>
                <If when={permitted()}>
                  <If when={link().canPair && !environments().some((item) => item.envId === link().envId)}>
                    <Button label={t("peer.addHere")} testID={`peer-pair-${link().envId}`}
                      onPress={() => addLinkedMachine(source(), link().envId)} />
                  </If>
                  <Button label={t("peer.renew")} testID={`peer-renew-${link().envId}`} onPress={() => editing.set(peerKey(link()))} />
                  <Button label={t("peer.remove")} onPress={() => void removeLink(props.env, link(), linked)} testID={`peer-remove-${link().envId}`} />
                </If>
              </SettingRow>
            )}
          </Each>
          <If when={permitted() && !data()?.error}>
            <AddRow label={t("peer.add")} testID="peer-add" onPress={() => editing.set("")} />
            <If when={environments().filter((item) => item.envId !== source()).length > 1}>
              <AddRow label={t("peer.batch")} testID="peer-batch" onPress={() => batch.set(true)} />
            </If>
          </If>
        </SettingGroup>
      </Target>
      <If when={batch() && permitted()}>
        <BatchDialog env={props.env} close={() => batch.set(false)} refresh={props.refresh} />
      </If>
      <If when={editing() !== null && permitted()}>
        <LinkDialog env={props.env} links={links()} initial={editing() ?? undefined} close={() => editing.set(null)} linked={linked} />
      </If>
    </If>
  );
}
