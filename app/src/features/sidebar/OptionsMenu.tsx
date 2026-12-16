import { t } from "nsh/i18n";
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

export function OptionsMenu() {
  return (
    <Menu
      label={t("sidebar.options")}
      align="start"
      width="default"
      trigger={
        <MenuIconTrigger icon="filter" active={filtersActive()} testID="sidebar-options" />
      }
    >
      <SubMenu label={t("sidebar.grouping")} value={groupings[sidebarView().grouping].label()} testID="sidebar-grouping">
        <Each of={groupingOrder}>
          {(grouping) => (
            <MenuItem
              checkable
              checked={sidebarView().grouping === grouping()}
              label={groupings[grouping()].label()}
              onSelect={() => setSidebarView({ grouping: grouping() })}
              testID={groupings[grouping()].testID}
            />
          )}
        </Each>
      </SubMenu>
      <SubMenu label={t("sidebar.ordering")} value={orderings[sidebarView().ordering]()} testID="sidebar-ordering">
        <Each of={orderingOrder}>
          {(ordering) => (
            <MenuItem checkable checked={sidebarView().ordering === ordering()} label={orderings[ordering()]()} onSelect={() => setSidebarView({ ordering: ordering() })} />
          )}
        </Each>
      </SubMenu>
      <MenuSeparator />
      <MenuHeader label={t("sidebar.filters")} action={filtersActive() ? t("sidebar.reset") : undefined} onAction={resetFilters} testID="sidebar-filters-reset" />
      <SubMenu label={t("sidebar.status")} dot={sidebarView().hidden.length > 0} testID="sidebar-status">
        <Each of={rowStates}>
          {(state) => (
            <MenuItem
              testID={`sidebar-status-${state()}`}
              checkable
              closeOnSelect={false}
              checked={!sidebarView().hidden.includes(state())}
              leading={<StatusGlyph state={state()} />}
              label={stateLabel(state())}
              onSelect={() => toggleHidden(state())}
            />
          )}
        </Each>
      </SubMenu>
      <MenuItem
        testID="sidebar-archived"
        checkable
        checked={sidebarView().archived}
        label={t("sidebar.archived")}
        onSelect={() => setSidebarView({ archived: !sidebarView().archived })}
      />
      <MenuSeparator />
      <MenuItem testID="sidebar-mark-read" label={t("sidebar.markAllRead")} onSelect={markAllRead} />
    </Menu>
  );
}
