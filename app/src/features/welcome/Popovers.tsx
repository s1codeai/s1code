import { Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { shortPath } from "../../shared/names";
import type { AgentKind, AgentView, PermissionMode, ProjectCandidateView } from "../../store/types";
import { AgentMark, GitHubLogo } from "../../ui/AgentLogo";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { PopBody, PopCheckRow, PopHint, PopLine, PopRow, PopRule } from "../../ui/Landing";
import { Chevron, Spinner } from "../../ui/motion";
import { scrollbarTheme } from "../../ui/scrollbar";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { permissionHint, permissionIcons, permissionLabel, permissionModes } from "../composer/permission";
import { accountIdentity } from "../settings/providers/status";
import { folderOf } from "../newthread/projectQuery";
import { chatsOf, fixAction, isWorking, usable, type FixAction, type Found, type Machine } from "./model";
import { countLine, machineLine, shortFix, stateWords, statusOf } from "./words";

export type Guide = { kind: AgentKind; name: string };

const accountNames: Partial<Record<AgentKind, () => string>> = {
  claude: () => t("welcome.account.claude"),
  codex: () => t("welcome.account.codex"),
  agy: () => t("welcome.account.agy"),
  grok: () => t("welcome.account.grok"),
};

export const accountName = (agent: AgentView) => accountNames[agent.kind]?.() ?? agent.name;

export function GuideLinks(props: { guides: Guide[]; onGuide: (kind: AgentKind) => void }) {
  return (
    <Each of={props.guides} key={(guide) => guide.kind}>
      {(guide) => (
        <Button size="small" quiet="3" label={guide().name} trailing={<Icon name="external" size={14} tone="4" />}
          testID={`welcome-guide-${guide().kind}`} onPress={() => props.onGuide(guide().kind)} />
      )}
    </Each>
  );
}

export function AgentsPop(props: {
  agents: Found[];
  views: AgentView[];
  accounts: AgentView[];
  guides: Guide[];
  onDefault: (id: string) => void;
  onFix: (agent: Found, action: FixAction) => void;
  onInstall: (id: string) => void;
  onGuide: (kind: AgentKind) => void;
}) {
  const adding = signal(false);
  const others = signal(false);
  const ready = () => usable(props.agents);
  const line = (agent: Found) => {
    const view = props.views.find((candidate) => candidate.agentId === agent.id);
    return agent.state === "ready" ? (view && accountIdentity(view)) || stateWords.ready() : statusOf(agent);
  };
  const offering = () => adding() || props.agents.length === 0;
  return (
    <PopBody testID="welcome-agents">
      <Each of={props.agents} key={(agent) => agent.id}>
        {(agent) => (
          <If when={agent().state === "ready"} else={
            <PopRow
              testID={`welcome-agent-${agent().id}`}
              leading={<AgentMark kind={agent().kind} size={20} />}
              title={agent().name}
              detail={line(agent())}
              failed={agent().state === "failed"}
              trailing={
                <If when={isWorking(agent()) ? null : fixAction(agent())} else={<Spinner />}>
                  {(action) => (
                    <Button size="small" variant="outline" label={shortFix[action()]()} labels={Object.values(shortFix).map((text) => text())} testID={`welcome-fix-${agent().id}`}
                      onPress={() => props.onFix(agent(), action())} />
                  )}
                </If>
              }
            />
          }>
            <PopRow
              testID={`welcome-agent-${agent().id}`}
              leading={<AgentMark kind={agent().kind} size={20} />}
              title={agent().name}
              detail={line(agent())}
              selected={ready()[0]?.id === agent().id}
              trailing={<If when={ready()[0]?.id === agent().id}><Icon name="check" size={16} tone="1" /></If>}
              onPress={() => props.onDefault(agent().id)}
            />
          </If>
        )}
      </Each>
      <If when={ready().length > 1}><PopHint text={t("welcome.pop.defaultHint")} /></If>
      <If when={props.accounts.length > 0 || props.guides.length > 0}>
        <If when={offering()} else={
          <PopLine quiet leading={<View class="w-5 items-center"><Icon name="plus" size={16} tone="3" /></View>} label={t("welcome.pop.add")} testID="welcome-agent-add" onPress={() => adding.set(true)} />
        }>
          <If when={props.agents.length > 0}><PopRule /></If>
          <Each of={props.accounts} key={(agent) => agent.agentId}>
            {(agent) => (
              <PopRow
                testID={`welcome-install-${agent().agentId}`}
                leading={<AgentMark kind={agent().kind} size={20} />}
                title={accountName(agent())}
                detail={t("welcome.tray.installs", { name: agent().name })}
                trailing={<Icon name="download" size={16} tone="3" />}
                onPress={() => props.onInstall(agent().agentId)}
              />
            )}
          </Each>
          <If when={props.guides.length > 0}>
            <View class="flex-row flex-wrap items-center gap-x-1 px-0.5 pb-0.5 pt-1">
              <Button size="small" quiet="3" label={t("welcome.link.others")} trailing={<Chevron open={others()} size={12} tone="4" />}
                testID="welcome-others" onPress={() => others.set(!others())} />
              <If when={others()}><GuideLinks guides={props.guides} onGuide={props.onGuide} /></If>
            </View>
          </If>
        </If>
      </If>
    </PopBody>
  );
}

function ProjectRows(props: { candidates: ProjectCandidateView[]; selection: ReadonlySet<string>; onToggle: (path: string) => void }) {
  return (
    <VirtualRows each={props.candidates} keyExtractor={(candidate) => candidate.path} estimatedItemSize={34}>
      {(candidate) => (
        <PopCheckRow
          testID={`welcome-project-${candidate().path}`}
          checked={props.selection.has(candidate().path)}
          title={candidate().title}
          detail={shortPath(folderOf(candidate().path) || candidate().path)}
          count={tn("welcome.projects.threads", chatsOf(candidate()))}
          marks={
            <View class="shrink-0 flex-row items-center gap-0.5">
              <Each of={candidate().sources} key={(kind) => kind}>{(kind) => <AgentMark kind={kind()} size={14} />}</Each>
            </View>
          }
          onPress={() => props.onToggle(candidate().path)}
        />
      )}
    </VirtualRows>
  );
}

export function ProjectsPop(props: {
  history: "idle" | "reading" | "ok" | "failed";
  main: ProjectCandidateView[];
  rest: ProjectCandidateView[];
  selection: ReadonlySet<string>;
  truncated: boolean;
  folder: string | null;
  clone: boolean;
  onToggle: (path: string) => void;
  onAll: (paths: string[], on: boolean) => void;
  onFolder: () => void;
  onClone: () => void;
  onReread: () => void;
}) {
  const unfolded = signal(false);
  const shown = () => [...props.main, ...(unfolded() ? props.rest : [])];
  const chosen = () => [...props.main, ...props.rest].filter((candidate) => props.selection.has(candidate.path));
  const partial = () => shown().some((candidate) => !props.selection.has(candidate.path));
  const chats = () => chosen().reduce((sum, candidate) => sum + chatsOf(candidate), 0);
  const any = () => props.main.length + props.rest.length > 0;
  return (
    <PopBody testID="welcome-projects">
      <If when={props.history !== "reading"} else={
        <PopRow testID="welcome-projects-reading" leading={<Spinner />} title={t("welcome.note.reading")} />
      }>
        <If when={any()} else={
          <>
            <PopRow
              testID="welcome-folder-pick"
              leading={<Icon name="folder-open" size={18} tone="3" />}
              title={t("welcome.pop.pick")}
              detail={props.folder && !props.clone ? t("welcome.note.picked", { name: props.folder }) : t("welcome.pop.pickSub")}
              selected={props.folder !== null && !props.clone}
              trailing={<Icon name={props.folder && !props.clone ? "check" : "chevron-right"} size={16} tone="3" />}
              onPress={props.onFolder}
            />
            <PopRow
              testID="welcome-folder-clone"
              leading={<GitHubLogo size={18} />}
              title={t("welcome.pop.clone")}
              detail={props.clone ? t("welcome.pop.cloneLater") : t("welcome.pop.cloneSub")}
              selected={props.clone}
              trailing={<Icon name={props.clone ? "check" : "chevron-right"} size={16} tone="3" />}
              onPress={props.onClone}
            />
            <If when={props.history === "failed"}>
              <PopLine quiet leading={<Icon name="refresh" size={16} tone="3" />} label={t("welcome.link.reread")} testID="welcome-reread" onPress={props.onReread} />
            </If>
          </>
        }>
          <View class="h-9 flex-row items-center gap-2 pl-2.5 pr-0.5">
            <View class="min-w-0 flex-1"><Txt size="small" tone="3" lines={1} testID="welcome-projects-count">{countLine(chosen().length, chats())}</Txt></View>
            <Button size="small" quiet="3" label={partial() ? t("welcome.pop.all") : t("welcome.pop.none")} labels={[t("welcome.pop.all"), t("welcome.pop.none")]} testID="welcome-projects-all"
              onPress={() => props.onAll(shown().map((candidate) => candidate.path), partial())} />
          </View>
          <Scroll scrollbar={scrollbarTheme} smoothWheel class="max-h-80">
            <ProjectRows candidates={props.main} selection={props.selection} onToggle={props.onToggle} />
            <If when={props.rest.length > 0}>
              <PopLine
                quiet
                testID="welcome-projects-more"
                leading={<Chevron open={unfolded()} size={14} tone="3" />}
                label={unfolded() ? tn("welcome.pop.less", props.rest.length) : tn("welcome.pop.more", props.rest.length)}
                onPress={() => unfolded.set(!unfolded())}
              />
              <If when={unfolded()}><ProjectRows candidates={props.rest} selection={props.selection} onToggle={props.onToggle} /></If>
            </If>
          </Scroll>
          <If when={props.truncated}><PopHint text={t("welcome.pop.truncated")} testID="welcome-projects-truncated" /></If>
        </If>
      </If>
    </PopBody>
  );
}

export function ModePop(props: { mode: PermissionMode; onMode: (mode: PermissionMode) => void }) {
  return (
    <PopBody testID="welcome-modes">
      <Each of={permissionModes} key={(mode) => mode}>
        {(mode) => (
          <PopRow
            wrap
            testID={`welcome-mode-${mode()}`}
            leading={<Icon name={permissionIcons[mode()]} size={18} tone="3" />}
            title={permissionLabel(mode())}
            detail={permissionHint(mode())}
            selected={props.mode === mode()}
            trailing={<View class="size-4 shrink-0"><If when={props.mode === mode()}><Icon name="check" size={16} tone="1" /></If></View>}
            onPress={() => props.onMode(mode())}
          />
        )}
      </Each>
    </PopBody>
  );
}

const machineSigns: Record<Machine["state"], "check" | "busy" | "alert" | null> = {
  online: "check",
  adding: "busy",
  pending: "busy",
  offline: null,
  denied: "alert",
};

export function MachinesPop(props: { machines: Machine[]; onManage: () => void }) {
  return (
    <PopBody testID="welcome-machines">
      <Each of={props.machines} key={(machine) => machine.id}>
        {(machine) => (
          <PopRow
            wrap
            testID={`welcome-machine-${machine().id}`}
            leading={<Icon name="cloud" size={18} tone="3" />}
            title={machine().name}
            detail={machineLine(machine())}
            quiet={machine().state === "offline" || machine().state === "denied"}
            trailing={
              <If when={machineSigns[machine().state]}>
                {(sign) => (
                  <If when={sign() !== "busy"} else={<Spinner />}>
                    <Icon name={sign() === "alert" ? "alert-circle" : "check"} size={16} tone={sign() === "alert" ? "destructive" : "3"} />
                  </If>
                )}
              </If>
            }
          />
        )}
      </Each>
      <PopRule />
      <PopLine quiet leading={<Icon name="settings" size={16} tone="3" />} label={t("welcome.foot.manage")} testID="welcome-machines-manage" onPress={props.onManage} />
    </PopBody>
  );
}
