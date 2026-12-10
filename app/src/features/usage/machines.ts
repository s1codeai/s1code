export type UsageSelection = ReadonlySet<string> | null;

export function selectedMachines<T extends { envId: string }>(machines: T[], selection: UsageSelection): T[] {
  return selection === null || machines.length < 2 ? machines : machines.filter((machine) => selection.has(machine.envId));
}

export function toggleUsageMachine(machineCount: number, selected: string[], envId: string): UsageSelection {
  const next = new Set(selected);
  if (next.has(envId)) next.delete(envId);
  else next.add(envId);
  return next.size === machineCount ? null : next;
}
