import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { persist } from "../../shared/feedback";
import { environmentName } from "../../shared/names";
import { defaultEnvId, environments, hasPermission, settingsIn } from "../../store/session";
import { saveAutoDone } from "../../store/settings";
import { Menu, MenuHeader, MenuIconTrigger, MenuItem, MenuSeparator, SubMenu } from "../../ui/Menu";
import { StatusGlyph, stateLabel } from "./StatusGlyph";
import { filtersActive, markAllRead, resetFilters, rowStates, setSidebarView, sidebarView, toggleHidden, type Grouping, type Ordering } from "./view";

const groupings: Record<Grouping, { label: () => string; testID: string }> = {
  workspace: { label: () => t("sidebar.grouping.workspace"), testID: "sidebar-grouping-workspace" },
  none: { label: () => t("sidebar.grouping.none"), testID: "sidebar-grouping-none" },
};

const orderings: Record<Ordering, () => string> = {
  updated: () => t("sidebar.ordering.updated"),
  created: () => t("sidebar.ordering.created"),
};

const groupingOrder: Grouping[] = ["workspace", "none"];
const orderingOrder: Ordering[] = ["updated", "created"];
const inactivityDays = [1, 3, 7, 14, 30];

function doneRule(envId: string) {
  const { sidebarAutoSettleOnMerge: merge, sidebarAutoSettleAfterDays: days } = settingsIn(envId);
  if (days == null) return merge ? t("sidebar.autoDone.mergeOnly") : t("worktree.cleanup.off");
  return merge ? t("sidebar.autoDone.both", { days }) : tn("sidebar.autoDone.days", days);
}

function DoneRules(props: { envId: string }) {
  const disabled = () => !hasPermission(props.envId, "settingsWrite");
  const merge = () => settingsIn(props.envId).sidebarAutoSettleOnMerge;
  const days = () => settingsIn(props.envId).sidebarAutoSettleAfterDays;
  return (
    <>
      <MenuItem compact checkable="multiple" checkSlot closeOnSelect={false} testID="sidebar-auto-merge"
        label={t("sidebar.autoDone.merge")} checked={merge()} disabled={disabled()}
        onSelect={() => persist(saveAutoDone(props.envId, { onMerge: !merge() }))} />
      <MenuSeparator />
      <MenuHeader label={t("sidebar.autoDone.byTime")} />
      <Each of={inactivityDays}>
        {(day) => (
          <MenuItem compact checkable closeOnSelect={false} testID={`sidebar-auto-days-${day()}`}
            label={tn("sidebar.autoDone.days", day())} checked={days() === day()} disabled={disabled()}
            onSelect={() => persist(saveAutoDone(props.envId, { afterDays: day() }))} />
        )}
      </Each>
      <MenuItem compact checkable closeOnSelect={false} testID="sidebar-auto-never"
        label={t("sidebar.autoDone.never")} checked={days() == null} disabled={disabled()}
        onSelect={() => persist(saveAutoDone(props.envId, { afterDays: null }))} />
    </>
  );
}

function AutoDoneMenu() {
  const multiple = () => environments().length > 1;
  return (
    <SubMenu compact width={multiple() ? "narrow" : "compact"} label={t("sidebar.autoDone")} value={multiple() ? t("new.machines") : doneRule(defaultEnvId())} testID="sidebar-auto-done">
      <If when={multiple()} else={<DoneRules envId={defaultEnvId()} />}>
        <Each of={environments()} key={(env) => env.envId}>
          {(env) => (
            <SubMenu compact width="compact" label={environmentName(env())} value={doneRule(env().envId)} testID={`sidebar-auto-env-${env().envId}`}>
              <DoneRules envId={env().envId} />
            </SubMenu>
          )}
        </Each>
      </If>
    </SubMenu>
  );
}

export function OptionsMenu() {
  return (
    <Menu
      label={t("sidebar.options")}
      align="start"
      width="narrow"
      trigger={
        <MenuIconTrigger icon="filter" active={filtersActive()} testID="sidebar-options" />
      }
    >
      <SubMenu compact width="compact" label={t("sidebar.grouping")} value={groupings[sidebarView().grouping].label()} testID="sidebar-grouping">
        <Each of={groupingOrder}>
          {(grouping) => (
            <MenuItem compact
              checkable
              checked={sidebarView().grouping === grouping()}
              label={groupings[grouping()].label()}
              onSelect={() => setSidebarView({ grouping: grouping() })}
              testID={groupings[grouping()].testID}
            />
          )}
        </Each>
      </SubMenu>
      <SubMenu compact width="compact" label={t("sidebar.ordering")} value={orderings[sidebarView().ordering]()} testID="sidebar-ordering">
        <Each of={orderingOrder}>
          {(ordering) => (
            <MenuItem compact checkable checked={sidebarView().ordering === ordering()} label={orderings[ordering()]()} onSelect={() => setSidebarView({ ordering: ordering() })} />
          )}
        </Each>
      </SubMenu>
      <SubMenu compact label={t("sidebar.status")} testID="sidebar-status"
        value={filtersActive() ? t("sidebar.show.count", { shown: rowStates.length - sidebarView().hidden.length, total: rowStates.length }) : t("sidebar.show.all")}>
        <Each of={rowStates}>
          {(state) => (
            <MenuItem
              testID={`sidebar-status-${state()}`}
              compact checkable="multiple" checkSlot
              closeOnSelect={false}
              checked={!sidebarView().hidden.includes(state())}
              leading={<StatusGlyph state={state()} />}
              label={stateLabel(state())}
              onSelect={() => toggleHidden(state())}
            />
          )}
        </Each>
      </SubMenu>
      <MenuSeparator />
      <AutoDoneMenu />
      <MenuSeparator />
      <MenuItem compact testID="sidebar-mark-read" label={t("sidebar.markAllRead")} onSelect={markAllRead} />
      <MenuItem compact testID="sidebar-filters-reset" label={t("sidebar.reset")} onSelect={resetFilters} />
    </Menu>
  );
}
