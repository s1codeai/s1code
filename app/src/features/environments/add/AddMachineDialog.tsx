import { computed, signal, untracked, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../../i18n/format";
import { watch } from "../../../lib/reactive";
import { nextFrame } from "../../../lib/timers";
import { connectConfigured } from "../../../shared/connectConfig";
import { isUnlinked } from "../../../shared/connection";
import { settingsOpen } from "../../../shared/dialogs";
import { machineName } from "../../../shared/names";
import { agentsIn, environmentOf, hasPermission, lacksAgent, remoteEnvironments } from "../../../store/session";
import type { RouteView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Dialog } from "../../../ui/Dialog";
import { Icon } from "../../../ui/Icon";
import type { IconName } from "../../../ui/icons";
import { isNarrow } from "../../../ui/layout";
import { Segmented } from "../../../ui/Segmented";
import { Txt } from "../../../ui/Txt";
import { startProjectIn } from "../../newthread/actions";
import { openMachine, openMachineAgents } from "../../settings/navigation";
import { leaveWelcome } from "../../welcome/Welcome";
import { type AddRequest, addRequest, type AddWay, receivePairingLinks, sshAvailable, trackDeviceName, trackRemovals } from "../actions";
import { routeNetworkName } from "../presentation";
import { connectWay } from "./ConnectWay";
import { linkWay } from "./LinkWay";
import { sshWay } from "./SshWay";
import { type Added, formHeight, type WayContext, type WayView } from "./way";

const headHeight = 60;

const labels: Record<AddWay, () => string> = {
  ssh: () => t("route.ssh"),
  connect: () => t("connect.title"),
  link: () => t("add.way.link"),
};

const hints: Record<AddWay, () => string> = {
  ssh: () => t("add.way.sshHint"),
  connect: () => t("add.way.connectHint"),
  link: () => t("add.way.linkHint"),
};

const icons: Record<AddWay, IconName> = { ssh: "terminal", connect: "cloud", link: "web" };

function openWays(request: AddRequest): AddWay[] {
  const ways: AddWay[] = [];
  if (sshAvailable()) ways.push("ssh");
  if (connectConfigured() && (!request.to || request.to.again)) ways.push("connect");
  ways.push("link");
  return ways;
}

function Ready(props: { added: Added }) {
  const env = () => environmentOf(props.added.envId);
  const agents = () => agentsIn(props.added.envId);
  const ready = () => agents().filter((agent) => agent.available).length;
  const looking = () => ready() === 0 && (agents().length === 0 || agents().some((agent) => agent.status === "checking"));
  const route = () => env()?.routes.find((item) => item.inUse);
  const via = (used: RouteView) => [
    t("route.via", { network: routeNetworkName(used) }),
    used.network === "ssh" ? used.origin.replace(/^ssh:\/\//, "") : "",
  ].filter(Boolean).join(" · ");
  const detail = () => {
    if (props.added.note) return props.added.note;
    if (props.added.known) return t("add.ready.another");
    if (ready() > 0) return tn("welcome.headlineReady", ready());
    return looking() ? t("add.ready.looking") : t("add.ready.noAgent");
  };
  return (
    <View class="flex-1 items-center justify-center gap-1.5 px-6" style={{ minHeight: headHeight + formHeight() }} testID="add-machine-ready">
      <View class="mb-1 size-9 items-center justify-center rounded-full bg-success/10"><Icon name="check" size={18} tone="success" /></View>
      <Txt size="title" weight="medium" lines={1}>{t("add.ready.title", { name: env() ? machineName(env()) : props.added.name })}</Txt>
      <Txt tone="3">{detail()}</Txt>
      <If when={route()}>{(used) => <Txt size="small" tone="3" lines={1} middle>{via(used())}</Txt>}</If>
    </View>
  );
}

function ReadyActions(props: { added: Added; done: () => ViewRef | undefined; close: () => void }) {
  const envId = () => props.added.envId;
  const offered = () => !props.added.known && hasPermission(envId(), "operate");
  let button: ViewRef | undefined;
  watch(offered, (shown) => nextFrame(() => (shown ? button : props.done())?.focus()));
  const next = () => {
    props.close();
    if (lacksAgent(envId())) return openMachineAgents(envId());
    leaveWelcome();
    startProjectIn(envId());
  };
  return (
    <If when={offered()}>
      <Button variant="solid" label={lacksAgent(envId()) ? t("add.ready.setUpAgent") : t("new.addProject")}
        labels={[t("add.ready.setUpAgent"), t("new.addProject")]} buttonRef={(view) => { button = view; }} onPress={next} testID="add-machine-next" />
    </If>
  );
}

function AddMachineDialog(props: { request: AddRequest }) {
  const request = untracked(() => props.request);
  const ways = openWays(request);
  const reached = new Set(untracked(remoteEnvironments).filter((env) => env.connection === "online").map((env) => env.envId));
  const chosen = request.incoming || request.address ? "link" : request.way;
  const way = signal<AddWay>(chosen && ways.includes(chosen) ? chosen : ways[0] ?? "link");
  const added = signal<Added | null>(null);
  const contextOf = (kind: AddWay): WayContext => ({
    expected: () => request.to?.envId,
    active: () => way() === kind && !added(),
    ready: ({ envId, name, note }) => {
      if (settingsOpen()) openMachine(envId);
      added.set({ envId, name: name ?? t("env.remote"), known: reached.has(envId), way: kind, note });
    },
  });
  const views: Record<AddWay, WayView> = {
    ssh: sshWay(contextOf("ssh"), { host: request.host }),
    connect: connectWay(contextOf("connect")),
    link: linkWay(contextOf("link"), { address: request.address, incoming: request.incoming, alone: ways.length === 1 }),
  };
  const view = () => views[way()];
  const back = computed(() => added() ? undefined : view().back());
  const holds = () => !added() && Object.values(views).some((each) => each.holds());
  const close = () => addRequest.set(null);
  let dismissButton: ViewRef | undefined;
  const target = () => request.to && environmentOf(request.to.envId);
  const left = untracked(() => {
    const env = target();
    return !!env && isUnlinked(env);
  });
  const title = () => {
    const env = target();
    if (!env) return t("machines.add");
    const name = machineName(env);
    if (!request.to?.again) return t("add.anotherTitle", { name });
    return left ? t("add.backTitle", { name }) : t("add.againTitle", { name });
  };
  const dismiss = () => {
    if (added()) return t("common.done");
    return back()?.label ?? view().dismiss?.() ?? t("common.cancel");
  };
  return (
    <Dialog
      open
      testID="add-machine"
      sticky={holds()}
      title={title()}
      dismissLabel={dismiss()}
      dismissTestID="add-machine-dismiss"
      dismissRef={(button) => { dismissButton = button; }}
      onSubmit={() => { if (!added()) view().submit(); }}
      onOpenChange={(open) => {
        if (open) return;
        const inner = back();
        if (inner) inner.run();
        else close();
      }}
      actions={<If when={added()} else={view().actions()}>{(done) => <ReadyActions added={done()} done={() => dismissButton} close={close} />}</If>}
    >
      <If when={added()} else={
        <View class="gap-3">
          <If when={ways.length > 1}>
            <View class="gap-1.5" classList={{ "justify-between": !isNarrow() }} style={isNarrow() ? undefined : { height: headHeight - 12 }}>
              <Segmented fill disabled={!!back()} testID="add-machine-way" label={t("remote.pair.method")} value={way()} onChange={way.set}
                options={ways.map((value) => ({ value, label: labels[value](), icon: icons[value], testID: `add-machine-way-${value}` }))} />
              <Txt size="small" tone="3" lines={isNarrow() ? undefined : 1}>{hints[way()]()}</Txt>
            </View>
          </If>
          {view().body()}
        </View>
      }>
        {(done) => <Ready added={done()} />}
      </If>
    </Dialog>
  );
}

export function AddMachineHost() {
  watch(() => true, receivePairingLinks);
  trackRemovals();
  trackDeviceName();
  const shown = () => {
    const request = addRequest();
    return request ? [request] : [];
  };
  return <Each of={shown()} key={(request) => request}>{(request) => <AddMachineDialog request={request()} />}</Each>;
}

