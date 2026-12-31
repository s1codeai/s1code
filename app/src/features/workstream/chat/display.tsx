import type { ThreadView } from "../../../store/types";
import { AgentText } from "../../thread/AgentText";
import { Bubble } from "../../thread/Bubble";
import { chatDisplay } from "../../thread/chatDisplay";
import { heldRow, type Display } from "../../thread/display";
import { drawPart, unfoldStep } from "../../thread/parts";
import { queuedRows, turnKey } from "../../thread/rows";
import { Ask } from "./AskCard";
import { DoingLine } from "./DoingLine";
import { Ended, StepsOnDemand } from "./OpenSteps";
import { createLeadProjector, type LeadRow } from "./rows";
import { Said, ToolsBeside } from "./Said";
import { SentChats } from "./SentChats";
import { clock, TimeMark } from "./TimeMark";

export const leadDisplay: Display<LeadRow> = {
  projector: createLeadProjector,
  queued: (items, follows) => queuedRows(items.filter((item) => !item.answersAsk), follows),
  speaker(row) {
    if (row.kind === "bubble") return "user";
    return row.kind === "said" ? "agent" : undefined;
  },
  unfold(rows, itemId, open, item) {
    if (item && !rows().some((row) => "itemId" in row && row.itemId === itemId)) open(turnKey(item.turnId));
    unfoldStep(rows, itemId, open);
  },
  draw(kind, row, place) {
    const as = heldRow<LeadRow>(kind, row);
    const { fresh, bound } = place;
    switch (kind) {
      case "time":
        return <TimeMark at={as<"time">().at} />;
      case "bubble":
        return <Bubble floating={clock} itemId={as<"bubble">().itemId} rowKey={as<"bubble">().key} setup={as<"bubble">().setup === true} fresh={fresh} bound={bound} />;
      case "said":
        return <Said itemId={as<"said">().itemId} from={as<"said">().from} steps={as<"said">().steps} toolsBelow={as<"said">().toolsBelow === true} bound={bound} />;
      case "text":
        return <ToolsBeside tools={as<"text">().tools}><AgentText size="step" itemId={as<"text">().itemId} bound={bound} /></ToolsBeside>;
      case "status":
        return <DoingLine turnId={as<"status">().turnId} doing={as<"status">().doing} lead={as<"status">().lead} hold={as<"status">().hold} steps={as<"status">().steps} />;
      case "loading":
        return <ToolsBeside tools={as<"loading">().tools}><StepsOnDemand turnId={as<"loading">().turnId} /></ToolsBeside>;
      case "ended":
        return <Ended stoppedAfterMs={as<"ended">().stoppedAfterMs} steps={as<"ended">().steps} />;
      case "ask":
        return <Ask itemId={as<"ask">().itemId} arrived={() => place.arrived(as<"ask">().key)} />;
      case "sent":
        return <SentChats chats={as<"sent">().chats} tools={as<"sent">().tools} />;
      default: {
        const part = drawPart(kind, row, place);
        return <ToolsBeside tools={as<typeof kind>().tools}>{part}</ToolsBeside>;
      }
    }
  },
};

export const displayOf = (thread: ThreadView | undefined): Display => (thread?.workstream ? leadDisplay : chatDisplay);
