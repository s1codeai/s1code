import { splitFits, type WorkbenchRoom } from "../../shared/layout";
import { activeWorkbenchPane, workbenchCoversChat, workbenchIsMaximized, workbenchOpen, workbenchOverlay, workbenchOwner } from "../../shared/panes";
import { projectSideOpen, projectSideOverlay, toggleProjectSide } from "../../shared/projectPanel";
import { threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { toggleThreadWorkbench } from "../workbench/tools";
import { shownProject } from "../workstream/page";

type Overlay = "full" | "edge" | undefined;
type Side = { owner: string | null; open: boolean; overlay: Overlay; maximized: boolean; covers: boolean; room: WorkbenchRoom };

function projectSide(project: ThreadView): Side {
  const overlay = projectSideOverlay(project);
  return { owner: threadKey(project), open: projectSideOpen(project), overlay, maximized: false, covers: overlay !== undefined, room: "project" };
}

function workbenchSide(): Side {
  const kind = activeWorkbenchPane()?.kind;
  const overlay = workbenchOverlay();
  return {
    owner: workbenchOwner(), open: workbenchOpen(), overlay, maximized: !overlay && workbenchIsMaximized(), covers: workbenchCoversChat(),
    room: kind === "browser" || kind === "render" ? "browser" : "tools",
  };
}

export function chatSide(): Side {
  const project = shownProject();
  return project ? projectSide(project) : workbenchSide();
}

export const sideBeside = () => chatSide().open && splitFits();

export function toggleSide() {
  const project = shownProject();
  if (project) toggleProjectSide(project);
  else toggleThreadWorkbench();
}
