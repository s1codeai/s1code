import { Glyph, type GlyphKind } from "../../ui/Glyph";

function kindOf(status: string, pending: boolean): GlyphKind {
  if (pending) return "warning";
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

export function StatusGlyph(props: { status: string; pending: boolean; testID?: string }) {
  return <Glyph kind={kindOf(props.status, props.pending)} testID={props.testID} />;
}
