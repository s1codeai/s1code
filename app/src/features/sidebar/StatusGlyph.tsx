import { Glyph, type GlyphKind } from "../../ui/Glyph";

export function planReady(status: string, interactionMode: string, pending: boolean): boolean {
  return !pending && interactionMode === "plan" && status === "completed";
}

function kindOf(status: string, pending: boolean, plan: boolean): GlyphKind {
  if (pending) return "warning";
  if (plan) return "plan";
  switch (status) {
    case "running":
      return "spin";
    case "waiting_approval":
      return "warning";
    case "waiting_children":
      return "hollow";
    case "completed":
      return "focus";
    case "failed":
    case "interrupted":
    case "cancelled":
      return "destructive";
    default:
      return "idle";
  }
}

export function StatusGlyph(props: { status: string; pending: boolean; planReady?: boolean; testID?: string }) {
  return <Glyph kind={kindOf(props.status, props.pending, props.planReady ?? false)} testID={props.testID} />;
}
