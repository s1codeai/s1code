import { Canvas, token, View } from "nsh";
import { t } from "nsh/i18n";
import type { PeerAccess } from "../../../store/types";
import { control, corner } from "../../../ui/control";
import { Icon } from "../../../ui/Icon";
import { Pressable } from "../../../ui/Pressable";
import { Tip } from "../../../ui/Tip";
import { Txt } from "../../../ui/Txt";
import { accessLabels } from "../LinkedMachines";
import { peerDash, peerWidth, type PeerDirection, type PeerLine, type PeerLists } from "./peerLines";
import type { Path } from "./peerLayout";

export function TwoWayArrows(props: { vertical?: boolean }) {
  return (
    <View class="flex-row shrink-0 items-center" accessibilityElementsHidden>
      <Icon name={props.vertical ? "arrow-up" : "arrow-left"} size={14} tone="link" />
      <View class="-ml-1.5"><Icon name={props.vertical ? "arrow-down" : "arrow-right"} size={14} tone="link" /></View>
    </View>
  );
}

export function AccessMeter(props: { access: PeerAccess }) {
  return (
    <View class="shrink-0 flex-row items-end gap-px" accessibilityElementsHidden>
      <Each of={Object.keys(peerWidth) as PeerAccess[]}>
        {(level, index) => (
          <View class="w-0.5" style={{ height: 3 + index() * 2 }} classList={{
            "bg-fg-4": peerWidth[level()] > peerWidth[props.access],
            "bg-link": peerWidth[level()] <= peerWidth[props.access],
          }} />
        )}
      </Each>
    </View>
  );
}

export function PeerPaths(props: {
  paths: Path[];
  edge: number;
  selected: string | null;
  hover: string | null;
  setHover: (id: string | null) => void;
  choose: (id: string) => void;
  label: (line: PeerLine) => string;
  directory: PeerLists;
}) {
  const active = (line: PeerLine) => (props.hover ?? props.selected) === line.id;
  const different = (line: PeerLine) => !!line.reverse && line.reverse.link.access !== line.first.link.access;
  const warning = (line: PeerLine) => props.directory.warning(line.first.link) || !!line.reverse && props.directory.warning(line.reverse.link);
  const levelTone = (line: PeerLine) => active(line) ? "link" : "2";
  const summary = (line: PeerLine) => different(line) ? t("map.different") : accessLabels[line.first.link.access]();
  return (
    <>
      <Canvas class="pointer-events-none absolute inset-0" draw={(cx) => {
        const edge = props.edge;
        for (const { line, x, start, end, badge } of [...props.paths].sort((a, b) => Number(active(a.line)) - Number(active(b.line)))) {
          const half = (y: number, direction: PeerDirection, arrow: boolean) => {
            const link = direction.link;
            const radius = Math.sign(badge - y) * 7;
            cx.lineWidth = peerWidth[link.access] + Number(active(line)) * 0.75;
            const stroke = props.directory.warning(link) ? token("warning") : token(active(line) || !props.selected && !props.hover ? "link" : "fg-4");
            cx.strokeStyle = stroke;
            cx.setLineDash(peerDash[link.status]);
            cx.beginPath();
            cx.moveTo(edge - (arrow ? 5 : 0), y);
            cx.lineTo(x + 7, y);
            cx.bezierCurveTo(x, y, x, y, x, y + radius);
            cx.lineTo(x, badge - Math.sign(badge - y) * 11);
            cx.stroke();
            if (!arrow) return;
            cx.setLineDash([]);
            cx.fillStyle = stroke;
            cx.beginPath();
            cx.moveTo(edge - 7, y - 4);
            cx.lineTo(edge, y);
            cx.lineTo(edge - 7, y + 4);
            cx.closePath();
            cx.fill();
          };
          half(start, line.reverse ?? line.first, !!line.reverse);
          half(end, line.first, true);
        }
      }} />
      <Each of={props.paths} key={(path) => path.line.id}>
        {(path) => {
          const line = () => path().line;
          const chosen = () => props.selected === line().id;
          return (
            <View class="absolute max-w-47" style={{ left: path().x - 9, top: path().badge - 12 }}>
              <Pressable label={props.label(line())} description={summary(line())}
                selected={chosen()} shape="context" testID={`env-map-path-${line().id}`}
                tooltip={<Tip label={props.label(line())} detail={summary(line())} />}
                onHoverChange={(hover) => props.setHover(hover ? line().id : null)} onPress={() => props.choose(line().id)}>
                <View class={`min-w-0 flex-row items-center gap-1.5 border bg-raised px-2 ${control[24].height} ${corner.round}`}
                  classList={{
                    "border-warning": warning(line()), "border-link": active(line()) && !warning(line()),
                    "border-line-2": !active(line()) && !warning(line()),
                  }}>
                  <If when={line().reverse} else={<Icon name={path().start < path().end ? "arrow-down" : "arrow-up"} size={14} tone="link" />}>
                    <TwoWayArrows vertical />
                  </If>
                  <If when={!different(line())}><AccessMeter access={line().first.link.access} /></If>
                  <Txt size="kbd" lines={1} shrink weight="medium" tone={warning(line()) ? "warning" : levelTone(line())}>{summary(line())}</Txt>
                </View>
              </Pressable>
            </View>
          );
        }}
      </Each>
    </>
  );
}
