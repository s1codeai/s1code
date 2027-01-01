import type { ThreadView } from "../../../store/types";
import { AgentText } from "../../thread/AgentText";
import { chatDisplay } from "../../thread/chatDisplay";
import { heldRow, type Display } from "../../thread/display";
import { drawPart, unfoldStep } from "../../thread/parts";
import { queuedRows, turnKey } from "../../thread/rows";
import { Ask } from "./AskCard";
import { ChatFiles } from "./ChatFiles";
import { Asked, Waiting } from "./Asked";
import { DoingLine } from "./DoingLine";
import { GoalSaved } from "./Goal";
import { Ended, StepsOnDemand } from "./OpenSteps";
import { createLeadProjector, type LeadRow } from "./rows";
import { Said } from "./Said";
import { SentChats } from "./SentChats";
import { TimeMark } from "./TimeMark";

export const leadDisplay: Display<LeadRow> = {
  projector: createLeadProjector,
  queued: (items, follows) => queuedRows(items.filter((item) => !item.answersAsk), follows).map((row, index) => ({ ...row, gap: index || !follows ? 6 : 16 })),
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
        return <Asked itemId={as<"bubble">().itemId} rowKey={as<"bubble">().key} fresh={fresh} bound={bound} />;
      case "queued":
        return <Waiting itemId={as<"queued">().itemId} />;
      case "said":
        return <Said itemId={as<"said">().itemId} from={as<"said">().from} steps={as<"said">().steps} bound={bound} />;
      case "text":
        return <AgentText size="step" itemId={as<"text">().itemId} bound={bound} />;
      case "status":
        return <DoingLine turnId={as<"status">().turnId} doing={as<"status">().doing} lead={as<"status">().lead} hold={as<"status">().hold} steps={as<"status">().steps} />;
      case "loading":
        return <StepsOnDemand turnId={as<"loading">().turnId} />;
      case "ended":
        return <Ended stoppedAfterMs={as<"ended">().stoppedAfterMs} steps={as<"ended">().steps} />;
      case "ask":
        return <Ask itemId={as<"ask">().itemId} arrived={() => place.arrived(as<"ask">().key)} />;
      case "files":
        return <ChatFiles itemIds={as<"files">().itemIds} />;
      case "goal":
        return <GoalSaved itemId={as<"goal">().itemId} />;
      case "sent":
        return <SentChats chats={as<"sent">().chats} />;
      default:
        return drawPart(kind, row, place);
    }
  },
};

export const displayOf = (thread: ThreadView | undefined): Display => (thread?.workstream ? leadDisplay : chatDisplay);
