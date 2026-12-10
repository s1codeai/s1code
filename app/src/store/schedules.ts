import { Client } from "s1-native";
import type { ActionResult, ScheduleRunNowResultView, ScheduledTaskView } from "./types";

export function setScheduledTaskEnabled(task: ScheduledTaskView, enabled: boolean): Promise<ActionResult> {
  return Client.setScheduledTaskEnabled(task.envId, task.taskId, enabled);
}

export function runScheduledTaskNow(task: ScheduledTaskView): Promise<ScheduleRunNowResultView> {
  return Client.runScheduledTaskNow(task.envId, task.taskId);
}

export function deleteScheduledTask(task: ScheduledTaskView): Promise<ActionResult> {
  return Client.deleteScheduledTask(task.envId, task.taskId);
}
