import { computed, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatClock, joinDots, joinSentences } from "../../i18n/format";
import { toggled } from "../../lib/collections";
import { task, watch } from "../../lib/reactive";
import { forMachines, peerHealth, peerKey, type PeerDirection, type PeerLists } from "./map/peerLines";
import { askConfirm } from "../../shared/confirm";
import { failureText } from "../../shared/failures";
import { linkedNotice } from "../../shared/notices";
import { machineName } from "../../shared/names";
import { matchesMachine } from "../../shared/machineSearch";
import { linkPeer, linkPeerWithCode, pairThroughPeer, peerLinkUsesLan, previewPeer } from "../../store/environments";
import { environments, hostKey } from "../../store/session";
import type { EnvironmentView, LinkRequestView, PeerAccess, PeerChoiceView, PeerLinkView, PeerOutcome, PeerProblem, PeerStatus } from "../../store/types";
import { Button } from "../../ui/Button";
import { Checkbox } from "../../ui/Checkbox";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { Glyph } from "../../ui/Glyph";
import { IconButton } from "../../ui/IconButton";
import { permissionHint, permissionIcons, permissionLabel, permissionModes } from "../composer/permission";
import { machineIcon } from "./map/machineLink";
import { Select } from "../../ui/Select";
import { SettingRow, SettingRows } from "../../ui/Setting";
import { busyStatus, errorStatus, StatusLine, warningStatus } from "../../ui/Status";
import { rowHover, settingCell } from "../../ui/styles";
import { TextField } from "../../ui/TextField";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { addRequest, defaultDeviceName, includesPairingCode, retry, toggleEnabled } from "./actions";
import { corner } from "../../ui/control";
import { settingText } from "../settings/rows";

export const peerRow = settingText("peer.title", { aliases: ["peer.add", "map.batch"], keywords: ["link", "peer", "agent", "双向", "回连"] });

export const accessLabels: Record<PeerAccess, () => string> = {
  readOnly: () => t("sharing.access.readOnly"),
  approvalRequired: () => permissionLabel("approvalRequired"),
  autoAcceptEdits: () => permissionLabel("autoAcceptEdits"),
  auto: () => permissionLabel("auto"),
  fullAccess: () => permissionLabel("fullAccess"),
};

export const accessHint: Record<PeerAccess, () => string> = {
  readOnly: () => t("peer.readHint"),
  approvalRequired: () => permissionHint("approvalRequired"),
  autoAcceptEdits: () => permissionHint("autoAcceptEdits"),
  auto: () => permissionHint("auto"),
  fullAccess: () => t("peer.fullHint"),
};

export const statuses: Record<PeerStatus, () => string> = {
  reachable: () => t("peer.reachable"),
  unreachable: () => t("peer.unreachable"),
  expired: () => t("peer.expired"),
};

export const problems: Record<PeerProblem, () => string> = {
  noAddress: () => t("peer.noAddress"),
  lanConfirmation: () => t("peer.lanChanged"),
  insecureRoute: () => t("peer.protected"),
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

export function peerStatus(link: PeerLinkView, now: number) {
  const health = peerHealth(link, now);
  switch (health.kind) {
    case "expired": return statuses.expired();
    case "failing": return problems[health.detail]();
    case "unreachable": return health.detail && health.detail !== "offline" ? problems[health.detail]() : statuses.unreachable();
    case "reachable":
      if (health.days === null) return statuses.reachable();
      return health.days === 1 ? t("peer.expiresToday") : t("peer.expiresSoon", { days: health.days });
  }
}

const LASTING = 366 * 86_400_000;

export function peerDescription(link: PeerLinkView, now: number, withDate = false) {
  const health = peerHealth(link, now);
  const date = withDate && health.kind !== "expired" && link.expiresAt - now < LASTING ? t("peer.expires", { date: formatClock(link.expiresAt, "24h", now) }) : "";
  return joinDots([peerStatus(link, now), accessLabels[link.access](), date].filter(Boolean));
}

export const peerAction = (link: PeerLinkView, now: number) =>
  peerHealth(link, now).kind === "expired" ? t("peer.renew") : t("peer.changeAccess");

const MANUAL = "manual";
export const peerLevels: PeerAccess[] = ["readOnly", ...permissionModes];

function lanConsent(scope: () => string | null) {
  const approved = signal(false);
  const current = computed(scope);
  watch(current, () => approved.set(false));
  return {
    allowed: () => current() !== null && approved(),
    required: () => current() !== null && !approved(),
    field: (busy: () => boolean) => (
      <If when={current() !== null}>
        <Checkbox checked={approved()} disabled={busy()} label={t("peer.lanTrust")} testID="peer-lan-trust" onChange={approved.set}>
          <View class="min-w-0 flex-1 gap-0.5">
            <Txt weight="medium" size="small">{t("peer.lanTrust")}</Txt>
            <Txt size="small" tone="warning">{t("peer.lanHint")}</Txt>
          </View>
        </Checkbox>
      </If>
    ),
  };
}

type LinkDialogProps = {
  env: EnvironmentView;
  links: PeerLinkView[];
  initial?: string;
  indirect?: PeerDirection;
  forHandoff?: boolean;
  level?: PeerAccess;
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
  const first = () => {
    if (props.initial) return hostKey(props.initial);
    if (props.request?.address) return MANUAL;
    const hint = props.request?.hint?.trim();
    if (hint) {
      const candidates = new Set(saved().filter((item) => matchesMachine(hint, machineName(item), item.advertisedLabel)).map((item) => item.envId));
      for (const link of props.links) if (matchesMachine(hint, link.label)) candidates.add(peerKey(link));
      const [unique] = candidates;
      if (unique && candidates.size === 1) return unique;
    }
    return saved().length || props.links.length ? "" : MANUAL;
  };
  const selected = signal(first());
  const prior = () => props.links.find((link) => peerKey(link) === selected());
  const existing = () => props.request && prior()?.status !== "expired" ? prior() : undefined;
  const renewing = () => !props.request && !!prior();
  const manual = () => selected() === MANUAL;
  const proposed = (link?: PeerLinkView) => {
    const level = props.level ?? link?.access ?? props.request?.access ?? "approvalRequired";
    return props.forHandoff && level === "readOnly" ? "approvalRequired" : level;
  };
  const access = signal<PeerAccess>(proposed(prior()));
  const back = signal(false);
  const address = signal(props.request?.address ?? prior()?.urls[0] ?? props.indirect?.link.urls[0] ?? "");
  const code = signal("");
  const paste = signal(false);
  const fullLink = () => includesPairingCode(address());
  const error = signal<PeerProblem | null>(null);
  const preview = useCandidates(source, saved, access, !props.request);
  const candidates = () => preview()?.choices ?? [];
  const checked = () => manual() ? undefined : candidates().find((choice) => choice.envId === selected());
  const target = () => saved().find((item) => item.envId === selected());
  const indirect = () => props.indirect?.target === selected() ? props.indirect : undefined;
  const offline = () => {
    const env = target();
    return env && !existing() && env.connection !== "online" ? env : undefined;
  };
  const forward = (): PeerProblem | null => {
    if (existing() || manual() || !selected() || !preview()) return null;
    const issue = preview()?.error;
    if (issue) return issue;
    const route = checked();
    if (route) return route.forward ?? null;
    return prior() || indirect() ? "noAddress" : "offline";
  };
  const canPaste = () => !existing() && !!selected() && !manual() && !!preview() && !preview()?.error && forward() !== "alreadyLinked";
  const pasting = () => manual() || (canPaste() && (paste() || (!!forward() && !offline())));
  const canReturn = () => !props.request && !!checked() && !pasting() && !forward() && !checked()?.back && !checked()?.via;
  const names = () => ({
    source: machineName(props.env),
    target: target() ? machineName(target()) : checked()?.label || prior()?.label || indirect()?.link.label || t("env.remote"),
  });
  const lan = lanConsent(() => {
    if (existing()) return null;
    if (pasting()) return peerLinkUsesLan(address()) ? JSON.stringify([source(), selected(), access(), address()]) : null;
    const route = checked();
    if (!route || forward() || (!route.lan && !(back() && canReturn() && route.backLan))) return null;
    return JSON.stringify([source(), selected(), access(), back(), route.urls, route.via]);
  });
  const canLink = () => !lan.required() && (pasting()
    ? !!address().trim() && (fullLink() || !!code().trim())
    : !!existing() || (!!checked() && !forward() && !preview.loading()));
  const reset = (next: string) => {
    selected.set(next);
    paste.set(false);
    access.set(proposed(prior()));
    address.set(prior()?.urls[0] ?? indirect()?.link.urls[0] ?? "");
    code.set("");
    error.set(null);
  };
  watch(computed(() => [selected(), access(), canReturn()].join("/")), () => {
    back.set(false);
    error.set(null);
  });
  const submit = task(async () => {
    if (!canLink()) return;
    error.set(null);
    const current = existing();
    if (current) return props.linked(null, current.envId);
    const direction = names();
    const to = manual() ? undefined : direction.target;
    const both = back() && canReturn();
    const result = await (pasting()
      ? linkPeerWithCode(source(), address().trim(), fullLink() ? "" : code(), access(), manual() ? null : selected(), renewing(), lan.allowed())
      : linkPeer(source(), selected(), access(), both, lan.allowed(), checked()?.via, renewing())).catch(() => null);
    if (!result?.environmentId || result.error) return error.set(result?.error ?? "unknown");
    code.set("");
    address.set("");
    if (!result.returnError && !props.request) linkedNotice(direction.source, to, both);
    props.linked(result.returnError ? t("peer.partial", { ...direction, reason: problems[result.returnError]() }) : null, result.environmentId);
  });
  const status = () => {
    if (submit.busy()) return null;
    const issue = error() ?? (!pasting() ? forward() : null);
    if (issue && (error() || !offline())) return errorStatus(problems[issue](), { testID: "peer-link-error" });
    return !manual() && preview.loading() ? busyStatus(t("peer.checking")) : null;
  };
  const options = () => {
    const direct = saved().map((item) => ({ value: item.envId, label: machineName(item) }));
    const extra = candidates().filter((route) => route.via && !direct.some((item) => item.value === route.envId))
      .map((route) => ({ value: route.envId, label: route.label }));
    const known = [...direct, ...extra];
    if (props.indirect && !known.some((item) => item.value === props.indirect?.target)) {
      known.push({ value: props.indirect.target, label: props.indirect.link.label });
    }
    for (const link of props.links) {
      if (!known.some((item) => item.value === peerKey(link))) known.push({ value: peerKey(link), label: link.label });
    }
    const requested = props.initial && hostKey(props.initial);
    if (props.request && requested && !known.some((item) => item.value === requested)) {
      known.push({ value: requested, label: props.request.hint || requested });
    }
    return [
      ...(!selected() ? [{ value: "", label: t("peer.choose"), disabled: true }] : []),
      ...known.map((item) => {
        const route = candidates().find((choice) => choice.envId === item.value);
        const via = saved().find((machine) => machine.envId === route?.via);
        const blocked = route?.forward === "offline" ? t("connection.offlineShort") : undefined;
        const detailIssue = blocked ?? (route?.forward ? problems[route.forward]() : undefined);
        const detail = via ? t("peer.via", { name: machineName(via) }) : detailIssue;
        const env = saved().find((known) => known.envId === item.value);
        const leading = () => <Icon name={env ? machineIcon(env) : "laptop"} size={16} tone="3" />;
        return { ...item, leading, disabled: !props.request && route?.forward === "alreadyLinked", detail };
      }),
      { value: MANUAL, label: t("peer.anotherAddress") },
    ];
  };
  const confirmLabel = () => {
    if (submit.busy()) return t("peer.linking");
    if (existing()) return t("peer.useExisting");
    const current = prior();
    if (renewing() && current && !back()) return peerAction(current, Date.now());
    return back() && canReturn() ? t("peer.both") : t("peer.link");
  };
  const instructions = () => {
    if (props.forHandoff && !back()) return t("move.linkRequiresWrite");
    if (back() && canReturn()) return t("peer.bothHint", names());
    const current = prior();
    if (renewing() && current) {
      return peerHealth(current, Date.now()).kind === "expired" ? t("peer.restoreAccess", names()) : t("peer.renewHint", names());
    }
    if (!selected() || manual()) return t("peer.explain");
    return t("peer.direction", names());
  };
  const reconnecting = () => offline()?.connection === "connecting";
  const useManual = () => {
    paste.set(!paste());
    code.set("");
    address.set(prior()?.urls[0] ?? indirect()?.link.urls[0] ?? "");
    error.set(null);
  };
  return (
    <Dialog open title={selected() && !manual() ? t("peer.linkTo", names()) : t("peer.dialog", { name: machineName(props.env) })}
      titleLines={2} testID="peer-dialog" dismissLabel={t("common.cancel")} dismissTestID="peer-cancel" busy={submit.busy()}
      meta={<IconButton icon="close" label={t("common.close")} disabled={submit.busy()} onPress={props.close} testID="peer-close" />}
      onSubmit={() => void submit()} onOpenChange={(open) => { if (!open) props.close(); }}
      actions={<Button variant="solid" icon="arrow-right" testID="peer-confirm" busy={submit.busy()} steady={submit.busy()}
        disabled={submit.busy() || !canLink()} label={confirmLabel()} labels={[t("peer.linking"), t("peer.useExisting"), t("peer.both"), t("peer.link")]} onPress={() => void submit()} />}>
      <Txt size="small" tone="2">{instructions()}</Txt>
      <View class="gap-1">
        <View class="flex-row flex-wrap items-center gap-x-2">
          <Txt size="small" weight="medium" grow>{t("peer.destination")}</Txt>
          <If when={canPaste() && (!forward() || offline())}>
            <Button size="small" label={paste() ? t("peer.automatic") : t("peer.paste")} labels={[t("peer.automatic"), t("peer.paste")]} testID="peer-paste"
              disabled={submit.busy()} onPress={useManual} />
          </If>
        </View>
        <Select testID="peer-target" label={t("peer.destination")} value={selected()} fill
          disabled={submit.busy()} options={options()} onChange={reset} />
        <If when={checked()?.via}>{(via) => <Txt size="small" tone="3">
          {t("peer.via", { name: machineName(saved().find((item) => item.envId === via())) })}
        </Txt>}</If>
      </View>
      <If when={!pasting() ? offline() : undefined}>
        {(env) => <View class={`flex-row flex-wrap items-center gap-2 border border-warning/25 bg-warning/10 p-3 ${corner.box}`} testID="peer-offline">
          <View class="min-w-35 flex-1" tooltip={<Tip label={t("peer.offlineHelp")} placement="top" />}>
            <Txt tone="warning">{t("peer.offlineTitle", { name: machineName(env()) })}</Txt>
          </View>
          <Button variant="outline" label={env().enabled ? t("remote.retry") : t("settings.env.local.turnOn")} labels={[t("remote.retry"), t("settings.env.local.turnOn")]} testID="peer-reconnect"
            busy={reconnecting()} disabled={submit.busy() || reconnecting()} onPress={() => env().enabled ? retry(env()) : toggleEnabled(env())} />
        </View>}
      </If>
      <If when={pasting()}>
        <If when={forward() !== "noAddress" ? forward() : null}>{(reason) => <Txt size="small" tone="3">{problems[reason()]()}</Txt>}</If>
        <TextField testID="peer-address" width="full" label={t("remote.pair.link")} placeholder={t("remote.pair.linkPlaceholder")}
          autoFocus masked={fullLink()} value={address()} disabled={submit.busy()}
          onEdit={(next) => { if (address().trim() !== next.trim()) code.set(""); address.set(next); error.set(null); }} />
        <If when={!fullLink()}>
          <TextField testID="peer-code" width="full" masked label={t("remote.pair.code")} placeholder={t("remote.pair.codePlaceholder")}
            value={code()} disabled={submit.busy()} onEdit={(next) => { code.set(next); error.set(null); }} />
        </If>
        <Txt size="small" tone="3">{t("peer.manualHint")}</Txt>
      </If>
      <If when={existing()} else={<AccessPicker access={access()} change={access.set} busy={submit.busy()} forHandoff={props.forHandoff} />}>
        {(link) => <SettingRow dense title={t("composer.permission")} description={accessLabels[link().access]()} />}
      </If>
      <If when={canReturn()}>
        <LinkBack checked={back()} label={t("peer.return", names())} disabled={submit.busy()} change={back.set}
          source={names().source} testID="peer-return" />
      </If>
      <If when={!props.request && !forward() && !pasting() && checked()?.back && checked()?.back !== "alreadyLinked" ? checked()?.back : null}>
        {(reason) => <Txt size="small" tone="3">{t("peer.returnBlocked", { ...names(), reason: problems[reason()]() })}</Txt>}
      </If>
      {lan.field(submit.busy)}
      <StatusLine status={status()} multiline />
      <If when={preview()?.error && !manual() && !preview.loading()}>
        <Button label={t("remote.retry")} onPress={preview.refetch} testID="peer-recheck" />
      </If>
    </Dialog>
  );
}

function AccessPicker(props: { access: PeerAccess; change: (access: PeerAccess) => void; busy: boolean; forHandoff?: boolean }) {
  const extra = () => props.access === "readOnly" || props.access === "fullAccess" ? "" : t("peer.accessLimit");
  return (
    <View class="gap-1.5">
      <Txt size="small" weight="medium">{t("peer.accessHere")}</Txt>
      <Select testID="peer-access" label={t("peer.accessHere")} value={props.access} disabled={props.busy} fill
        options={peerLevels.filter((level) => !props.forHandoff || level !== "readOnly").map((level) => ({
          value: level, label: accessLabels[level](), description: accessHint[level](),
          leading: () => <Icon name={level === "readOnly" ? "shield" : permissionIcons[level]} size={16} tone="3" />,
        }))} onChange={props.change} />
      <View>
        <Txt size="small" tone="2">{accessHint[props.access]()}</Txt>
        <If when={extra()}>{(text) => <Txt size="small" tone="3">{text()}</Txt>}</If>
      </View>
    </View>
  );
}

function LinkBack(props: {
  checked: boolean; label: string; source: string; disabled: boolean; change: (checked: boolean) => void;
  testID: string; oneWay?: number;
}) {
  return (
    <Checkbox checked={props.checked} label={props.label} disabled={props.disabled} onChange={props.change} testID={props.testID}>
      <View class="min-w-0 flex-1 gap-0.5">
        <Txt size="small" weight="medium">{props.label}</Txt>
        <Txt size="small" tone="3">{t("peer.returnHint", { name: props.source })}</Txt>
        <If when={props.checked ? props.oneWay : undefined}>
          {(count) => <Txt size="small" tone="warning">{t("peer.returnOneWay", { count: count() })}</Txt>}
        </If>
      </View>
    </Checkbox>
  );
}

type BatchOutcome = PeerOutcome & { both: boolean };

function batchDetail(choice: PeerChoiceView, result?: BatchOutcome): string | undefined {
  if (result?.error) return problems[result.error]();
  if (result?.returnError) return t("peer.batchPartial", { reason: problems[result.returnError]() });
  if (result) return result.both ? t("peer.batchBoth") : t("peer.batchLinked");
  if (choice.forward) return problems[choice.forward]();
  if (choice.back === "alreadyLinked") return t("peer.hasReturn");
  if (choice.back) return t("peer.noReturn", { reason: problems[choice.back]() });
  return undefined;
}

function BatchTarget(props: {
  name: string; entry: PeerChoiceView; result?: BatchOutcome; linking: boolean; checked: boolean;
  disabled: boolean; toggle: (on: boolean) => void;
}) {
  const detail = () => props.linking ? t("peer.linking") : batchDetail(props.entry, props.result);
  const failed = () => !!props.result?.error || !!props.result?.returnError;
  const settled = () => failed() ? "warning" : "success";
  return (
    <View class={`${settingCell} py-2.5`} classList={{ [rowHover]: !props.disabled }}>
      <Checkbox checked={props.checked} label={props.name} disabled={props.disabled} keepContent
        testID={`peer-batch-pick-${props.entry.envId}`} onChange={props.toggle}>
        <Icon name="laptop" size={16} tone="3" />
        <View class="min-w-0 flex-1">
          <Txt weight="medium" lines={1}>{props.name}</Txt>
          <If when={detail()}>{(text) => <Txt size="small" tone={failed() ? "destructive" : "3"}>{text()}</Txt>}</If>
        </View>
        <If when={props.linking || props.result}>
          <Glyph kind={props.linking ? "spin" : settled()} />
        </If>
      </Checkbox>
    </View>
  );
}

export function BatchDialog(props: {
  env: EnvironmentView; initial?: string[]; presetOnly?: boolean; close: () => void; refresh: () => void;
}) {
  const source = () => props.env.envId;
  const others = () => environments().filter((env) => env.envId !== source() && (!props.presetOnly || props.initial?.includes(env.envId)));
  const selected = signal(new Set<string>(props.initial));
  const access = signal<PeerAccess>("approvalRequired");
  const back = signal(false);
  const results = signal(new Map<string, BatchOutcome>());
  const linking = signal(new Set<string>());
  const preview = useCandidates(source, others, access, false);
  const choices = () => (preview()?.choices ?? []).filter((entry) => !entry.via && others().some((env) => env.envId === entry.envId));
  const completed = (id: string) => results().has(id) && !results().get(id)?.error;
  const eligible = (item: PeerChoiceView) => !item.forward && !completed(item.envId);
  const selectable = () => choices().filter(eligible);
  const chosen = () => selectable().filter((entry) => selected().has(entry.envId));
  const all = () => chosen().length > 0 && chosen().length === selectable().length;
  const returning = () => chosen().filter((item) => !item.back);
  const needsLan = (item: PeerChoiceView) => item.lan || (back() && !item.back && item.backLan);
  const lan = lanConsent(() => chosen().some(needsLan)
    ? JSON.stringify([source(), access(), back(), chosen().map((item) => [item.envId, item.urls])]) : null);
  const label = (item: PeerChoiceView) => {
    const known = others().find((e) => e.envId === item.envId);
    return known ? machineName(known) : item.label;
  };
  const select = (next: Set<string>) => {
    selected.set(next);
    back.set(false);
  };
  watch(computed(() => returning().map((entry) => entry.envId).join("\n")), () => back.set(false));
  const submit = task(async () => {
    if (preview.loading() || preview()?.error || lan.required()) return;
    const queue = chosen();
    if (!queue.length) return;
    const withReturn = back();
    const trusted = new Set(lan.allowed() ? queue.filter(needsLan).map((item) => item.envId) : []);
    const permission = access();
    const from = source();
    linking.set(new Set(queue.map((item) => item.envId)));
    await forMachines(queue, async (item) => {
      const both = withReturn && !item.back;
      const result: PeerOutcome = await linkPeer(from, item.envId, permission, both, trusted.has(item.envId))
        .catch(() => ({ error: "unknown" as const, returnError: null, environmentId: null }));
      results.update((next) => new Map(next).set(item.envId, { ...result, both }));
      linking.update((next) => toggled(next, item.envId, false));
      if (!result.error) selected.update((next) => toggled(next, item.envId, false));
    });
    props.refresh();
  });
  const summary = () => {
    const outcomes = [...results().values()];
    if (!outcomes.length || submit.busy()) return undefined;
    const linked = outcomes.filter((outcome) => !outcome.error).length;
    const partial = outcomes.filter((outcome) => !!outcome.returnError).length;
    const failed = outcomes.length - linked;
    const text = joinSentences([
      failed ? t("peer.batchSummary", { linked, total: outcomes.length }) : t("peer.batchDone"),
      partial ? t("peer.batchReverseFailed", { count: partial }) : "",
    ]);
    return failed || partial ? warningStatus(text) : { tone: "neutral" as const, text };
  };
  const status = () => {
    if (preview.loading()) return busyStatus(t("peer.checking"));
    const error = preview()?.error;
    if (error) return errorStatus(problems[error]());
    return summary();
  };
  const locked = () => submit.busy() || preview.loading() || !!preview()?.error;
  const sourceName = () => machineName(props.env);
  const reverseCount = () => returning().length;
  return (
    <Dialog open testID="peer-batch-dialog" titleLines={2} title={t("peer.batchTitle", { name: sourceName() })}
      busy={submit.busy()} dismissLabel={results().size ? t("common.done") : t("common.cancel")} dismissTestID="peer-batch-close"
      meta={<IconButton icon="close" disabled={submit.busy()} onPress={props.close} label={t("common.close")} testID="peer-batch-dismiss" />}
      onSubmit={() => void submit()} onOpenChange={(open) => { if (!open) props.close(); }}
      actions={<If when={!results().size || submit.busy() || chosen().length}>
        <Button variant="solid" icon="arrow-right" testID="peer-batch-confirm"
          label={submit.busy() ? t("peer.linking") : t("peer.batchConfirm", { count: chosen().length })} labels={[t("peer.linking"), t("peer.batchConfirm", { count: selectable().length })]}
          disabled={locked() || !chosen().length || lan.required()} steady={submit.busy()} busy={submit.busy()} onPress={() => void submit()} />
      </If>}>
      <Txt tone="2" size="small">{t("peer.batchHint")}</Txt>
      <View class="gap-1">
        <View class="flex-row items-center justify-between">
          <Txt size="small" weight="medium">{t("peer.batchTargets")}</Txt>
          <Button size="small" testID="peer-batch-all" label={all() ? t("peer.selectNone") : t("peer.selectAll")} labels={[t("peer.selectNone"), t("peer.selectAll")]}
            disabled={locked() || !selectable().length}
            onPress={() => select(new Set(all() ? [] : selectable().map((entry) => entry.envId)))} />
        </View>
        <If when={choices().length > 0}>
          <View class={`overflow-hidden border border-line-2 ${corner.box}`}>
            <SettingRows>
              <Each of={choices()} key={(entry) => entry.envId}>
                {(entry) => <BatchTarget entry={entry()} name={label(entry())} linking={linking().has(entry().envId)}
                  result={results().get(entry().envId)} checked={eligible(entry()) && selected().has(entry().envId)}
                  disabled={locked() || !eligible(entry())} toggle={(on) => select(toggled(selected(), entry().envId, on))} />}
              </Each>
            </SettingRows>
          </View>
        </If>
        <If when={!locked() && !choices().length}><Txt tone="3" size="small">{t("peer.batchEmpty")}</Txt></If>
        <StatusLine status={status()} multiline testID="peer-batch-status" />
        <If when={preview()?.error && !preview.loading()}>
          <Button label={t("remote.retry")} onPress={preview.refetch} testID="peer-batch-recheck" />
        </If>
      </View>
      <AccessPicker access={access()} busy={submit.busy()} change={(value) => { access.set(value); back.set(false); }} />
      <If when={selectable().some((entry) => !entry.back)}>
        <LinkBack checked={back()} label={reverseCount() ? t("peer.batchBack", { count: reverseCount() }) : t("peer.batchBackEmpty")}
          source={sourceName()} oneWay={chosen().length - reverseCount()} disabled={locked() || !reverseCount()} change={back.set} testID="peer-batch-back" />
      </If>
      {lan.field(submit.busy)}
    </Dialog>
  );
}

export function UnlinkButton(props: {
  env: EnvironmentView;
  link: PeerLinkView;
  directory: PeerLists;
  testID: string;
  refresh: () => void;
  notify: (message: string | null) => void;
}) {
  const busy = () => props.directory.removing(props.env.envId, props.link);
  const remove = task(async () => {
    const env = props.env;
    const link = props.link;
    const confirmed = await askConfirm({
      title: t("peer.removeTitle", { name: link.label }),
      body: t("peer.removeHint", { source: machineName(env), target: link.label }),
      target: { icon: "laptop", name: link.label }, action: t("peer.remove"), destructive: true,
    });
    if (!confirmed) return;
    props.notify(null);
    const result = await props.directory.remove(env.envId, link).catch(() => ({ failed: true } as const));
    if (!result) return;
    if ("failed" in result) props.notify(t("peer.unknown"));
    else if (result.changed) props.notify(t("map.relinkFirst"));
    else if (result.error) props.notify(failureText(result.error));
    else if (!result.endedThere) props.notify(t("peer.onlyHere", { name: link.label }));
    props.refresh();
  });
  return (
    <Button variant="dangerOutline" size="small" icon="trash" testID={props.testID}
      label={busy() ? t("map.unlinking") : t("peer.remove")} labels={[t("map.unlinking"), t("peer.remove")]} busy={busy()} steady={busy()}
      disabled={remove.busy() || busy()} onPress={() => void remove()} />
  );
}

export async function linkQuietly(source: string, target: string, access: PeerAccess, renew: boolean): Promise<PeerOutcome | "ask"> {
  const checked = await previewPeer(source, [target], access, renew).catch(() => null);
  const route = checked?.choices.find((item) => item.envId === target);
  if (!route || route.forward || route.lan || route.via) return "ask";
  return linkPeer(source, target, access, false, false, null, renew).catch((): PeerOutcome => ({ error: "unknown" }));
}

export function addLinkedMachine(source: string, target: string) {
  addRequest.set({ incoming: pairThroughPeer(source, target, defaultDeviceName()) });
}
