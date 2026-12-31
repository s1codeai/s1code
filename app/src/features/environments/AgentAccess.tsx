import { computed, signal } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { reportAsync } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { machineName } from "../../shared/names";
import { revokeAuthorizedClient, setAgentPolicy } from "../../store/environments";
import { environmentOf, environments, hasPermission, hostKey, LOCAL, localEnvironment } from "../../store/session";
import type { AgentPolicy, AuthorizedClientView, EnvironmentView, PeerAccess } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Select } from "../../ui/Select";
import { RowEnd, SettingGroup, SettingRow } from "../../ui/Setting";
import { errorStatus, warningStatus } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { SkeletonRows } from "../../ui/Skeleton";
import { SelectRow, settingText, Target } from "../settings/rows";
import { type HostAccess, refreshed } from "./Access";
import { accessLabels, addLinkedMachine, BatchDialog, LinkDialog, linkQuietly, peerAction, peerLevels, peerRow, peerStatus, problems } from "./LinkedMachines";
import { useAim } from "./waySwitches";
import { machineIcon } from "./map/machineLink";
import { type PeerDirection, peerHealth, peerKey, type PeerLists } from "./map/peerLines";

const policyRow = settingText("peer.policy", { aliases: ["peer.title"], keywords: ["agent", "ask", "allow", "智能体"] });

export const agentRows = () => (environments().length > 1 ? [peerRow, policyRow] : []);

const policies: Record<AgentPolicy, () => string> = {
  ask: () => t("peer.policy.ask"),
  allow: () => t("peer.policy.allow"),
  never: () => t("peer.policy.never"),
};

type Level = PeerAccess | typeof NONE;
type Direction = { source: string; target: string; link?: PeerDirection["link"] };
type Editing = { source: string; target: string; level?: PeerAccess };

const CLIENT_PREFIX = "s1code · ";
const NONE = "none";

const uses = (source: string, target: string, targetName: string) =>
  target === LOCAL ? t("peer.usesThis", { source }) : t("peer.uses", { source, target: targetName });

function directionsOf(envId: string, directory: PeerLists): Direction[] {
  const linkOf = (source: string, target: string) => directory.read(source)?.links.find((link) => peerKey(link) === target);
  const others = environments().map((env) => env.envId).filter((id) => id !== envId);
  const beside = envId !== LOCAL && localEnvironment() && directory.read(LOCAL)?.supported ? LOCAL : undefined;
  const incoming = others.map((source) => ({ source, target: envId, link: linkOf(source, envId) }));
  const outgoing = (directory.read(envId)?.links ?? []).map((link) => ({ source: envId, target: peerKey(link), link }));
  const missing = beside && !outgoing.some((direction) => direction.target === beside) ? [{ source: envId, target: beside }] : [];
  return [...incoming.filter((direction) => direction.link || direction.source === beside), ...missing, ...outgoing];
}

function DirectionRow(props: {
  direction: Direction;
  directory: PeerLists;
  blocked: boolean;
  edit: (editing: Editing) => void;
  refresh: () => void;
}) {
  const link = () => props.direction.link;
  const name = (envId: string) => {
    const env = environmentOf(envId);
    return env ? machineName(env) : link()?.label ?? envId;
  };
  const problem = signal<string | null>(null);
  const manageable = () => hasPermission(props.direction.source, "accessWrite") && props.directory.read(props.direction.source)?.supported === true;
  const aim = useAim<Level>(link);
  const next = signal<Level | null>(null);
  const refuse = (reason: string) => {
    aim.miss();
    problem.set(reason);
  };
  const change = task(async (choice: Level) => {
    const { source, target } = props.direction;
    const held = link();
    problem.set(null);
    if (choice === NONE && !held) return;
    aim.at(choice);
    if (choice === NONE) {
      const result = held && await props.directory.remove(source, held).catch(() => null);
      if (result && "error" in result && result.error) refuse(failureText(result.error));
      else if (!result) refuse(t("peer.unknown"));
      return props.refresh();
    }
    const result = await linkQuietly(source, target, choice, !!held);
    if (result === "ask") {
      aim.miss();
      return props.edit({ source, target, level: choice });
    }
    if (result.error) refuse(problems[result.error]());
    props.refresh();
  });
  const settling = () => change.busy() || props.directory.loading();
  const choose = (choice: Level) => {
    if (settling()) next.set(choice);
    else void change(choice);
  };
  watch(computed(() => settling() ? null : next()), (choice) => {
    if (choice === null) return;
    next.set(null);
    if (choice !== (link()?.access ?? NONE)) void change(choice);
  });
  const removing = () => {
    const held = link();
    return held ? props.directory.removing(props.direction.source, held) : false;
  };
  const status = () => {
    const failed = problem();
    if (failed) return errorStatus(failed);
    const held = link();
    return held && props.directory.warning(held) ? warningStatus(peerStatus(held, props.directory.now())) : null;
  };
  const target = () => name(props.direction.target);
  const ended = () => {
    const held = link();
    return !!held && peerHealth(held, props.directory.now()).kind === "expired";
  };
  return (
    <SettingRow
      title={uses(name(props.direction.source), props.direction.target, target())}
      leading={<Icon name="agent" size={16} tone="3" />}
      status={status()}
      testID={`peer-row-${props.direction.source}-${props.direction.target}`}
    >
      <If when={link()?.canPair && !environmentOf(props.direction.target)}>
        <Button label={t("peer.addHere")} testID={`peer-pair-${props.direction.target}`} onPress={() => addLinkedMachine(props.direction.source, props.direction.target)} />
      </If>
      <If when={manageable() && ended() ? link() : undefined}>
        {(held) => <Button variant="outline" label={peerAction(held(), props.directory.now())} disabled={change.busy() || removing()}
          testID={`peer-renew-${props.direction.source}-${props.direction.target}`} onPress={() => props.edit(props.direction)} />}
      </If>
      <If when={props.blocked && !link()} else={
        <Select testID={`peer-level-${props.direction.source}-${props.direction.target}`} label={uses(name(props.direction.source), props.direction.target, target())}
          value={next() ?? aim.value() ?? link()?.access ?? NONE} busy={change.busy() || removing()} disabled={!manageable()}
          options={[{ value: NONE, label: t("peer.notAllowed") }, ...peerLevels.map((level) => ({ value: level, label: accessLabels[level]() }))]}
          onChange={choose} />
      }>
        <Txt size="small" tone="3">{t("peer.neverHint", { target: target() })}</Txt>
      </If>
    </SettingRow>
  );
}

function VisitorRow(props: { envId: string; client: AuthorizedClientView; manage: boolean }) {
  const source = () => props.client.name.startsWith(CLIENT_PREFIX) ? props.client.name.slice(CLIENT_PREFIX.length) : props.client.name;
  const env = () => environmentOf(props.envId);
  const title = () => uses(source(), props.envId, machineName(env()));
  const end = task(() => reportAsync(refreshed(revokeAuthorizedClient(props.envId, props.client.id, "session"))));
  const level = () => props.client.peerAccess ? accessLabels[props.client.peerAccess]() : t("sharing.unknownMode");
  return (
    <SettingRow title={title()} leading={<Icon name="agent" size={16} tone="3" />} testID={`peer-visitor-${props.client.id}`}>
      <Txt size="small" tone="3">{level()}</Txt>
      <If when={props.manage}>
        <RowEnd><IconButton icon="trash" label={t("sharing.removeNamed", { name: title() })} busy={end.busy()} disabled={end.busy()}
          onPress={() => void end()} testID={`peer-visitor-end-${props.client.id}`} /></RowEnd>
      </If>
    </SettingRow>
  );
}

function AddMenu(props: { env: EnvironmentView; blocked: boolean; candidates: EnvironmentView[]; edit: (editing: Editing) => void; batch?: () => void }) {
  return (
    <Menu label={t("peer.add")} align="end" trigger={<MenuIconTrigger icon="plus" label={t("peer.add")} testID="peer-add-menu" />}>
      <MenuItem icon="agent" label={t("peer.addOut", { source: machineName(props.env) })} asks onSelect={() => props.edit({ source: props.env.envId, target: "" })} testID="peer-add" />
      <If when={!props.blocked}>
        <Each of={props.candidates} key={(env) => env.envId}>
          {(env) => <MenuItem icon={machineIcon(env())} asks label={uses(machineName(env()), props.env.envId, machineName(props.env))} onSelect={() => props.edit({ source: env().envId, target: props.env.envId })} testID={`peer-allow-${env().envId}`} />}
        </Each>
      </If>
      <If when={props.batch}>
        {(batch) => (
          <>
            <MenuSeparator />
            <MenuItem icon="link" label={t("map.batch")} asks onSelect={() => batch()()} testID="peer-batch" />
          </>
        )}
      </If>
    </Menu>
  );
}

export function AgentAccess(props: { env: EnvironmentView; access: HostAccess; directory: PeerLists; refresh: () => void }) {
  const envId = () => props.env.envId;
  const data = () => props.directory.read(envId());
  const view = () => props.access.view();
  const open = () => view()?.sharing !== false;
  const blocked = () => view()?.agents === "never" || !open();
  const directions = computed(() => directionsOf(envId(), props.directory));
  const visitors = computed(() => {
    const shown = new Set(directions().filter((direction) => direction.target === envId() && direction.link).map((direction) => direction.source));
    return (view()?.clients ?? []).filter((client) => client.agentLink && client.revokedAt == null && !(client.envId && shown.has(hostKey(client.envId)))
      && !(client.envId == null && [...shown].some((source) => CLIENT_PREFIX + machineName(environmentOf(source)) === client.name)));
  });
  const writable = () => hasPermission(envId(), "accessWrite");
  const editing = signal<Editing | null>(null);
  const batch = signal(false);
  const notice = signal<string | null>(null);
  const candidates = () => environments().filter((env) => env.envId !== envId() && env.connection === "online" && hasPermission(env.envId, "accessWrite")
    && !directions().some((direction) => direction.source === env.envId));
  const linked = (message: string | null) => {
    editing.set(null);
    notice.set(message);
    props.refresh();
  };
  const save = (policy: AgentPolicy) => refreshed(setAgentPolicy(envId(), policy));
  const several = () => environments().length > 1;
  const waiting = () => !data() && props.directory.loading() && several();
  const shown = () => (data()?.supported || waiting()) && hasPermission(envId(), "accessRead")
    && (several() || directions().some((direction) => direction.link) || visitors().length > 0);
  watch(computed(envId), () => { editing.set(null); notice.set(null); batch.set(false); });
  return (
    <If when={shown()}>
      <Target entry={peerRow}>
        <SettingGroup testID="peer-group" label={peerRow.label()} trailing={
          <>
            <IconButton size="small" icon="refresh" label={t("connect.refresh")} testID="peer-refresh"
              busy={props.directory.loading()} disabled={props.directory.loading()} onPress={props.directory.refresh} />
            <If when={writable() && !data()?.error}>
              <AddMenu env={props.env} blocked={blocked()} candidates={candidates()} edit={editing.set}
                batch={environments().length > 2 ? () => batch.set(true) : undefined} />
            </If>
          </>
        }>
          <If when={open() ? view()?.agents : undefined}>
            {(policy) => (
              <SelectRow entry={policyRow} title={envId() === LOCAL ? undefined : t("peer.policyOn", { name: machineName(props.env) })} testID="peer-policy" disabled={!writable()} value={policy()}
                options={(["ask", "allow", "never"] as const).map((value) => ({ value, label: policies[value]() }))} save={save} />
            )}
          </If>
          <If when={waiting()}><SkeletonRows look="setting" count={2} label={peerRow.label()} testID="peer-loading" /></If>
          <Each of={directions()} key={(direction) => `${direction.source}>${direction.target}`}>
            {(direction) => <DirectionRow direction={direction()} directory={props.directory} refresh={props.refresh} edit={editing.set}
              blocked={direction().target === envId() && blocked()} />}
          </Each>
          <Each of={visitors()} key={(client) => client.id}>
            {(client) => <VisitorRow envId={envId()} client={client()} manage={writable()} />}
          </Each>
          <If when={data()?.error ? failureText(data()?.error) : notice()}>
            {(text) => <SettingRow dense title={text()} testID="peer-notice" />}
          </If>
        </SettingGroup>
      </Target>
      <If when={batch() && writable()}>
        <BatchDialog env={props.env} close={() => batch.set(false)} refresh={props.refresh} />
      </If>
      <If when={editing()}>
        {(edit) => <If when={environmentOf(edit().source)}>
          {(source) => <LinkDialog env={source()} links={props.directory.read(edit().source)?.links ?? []} initial={edit().target || undefined} level={edit().level}
            close={() => editing.set(null)} linked={linked} />}
        </If>}
      </If>
    </If>
  );
}
