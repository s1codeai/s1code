import { AGENTS } from "./agents.ts";
import { PARTS, TRACK, WIDTH, pose, round, type Car } from "./track.ts";
import { MARK, iconBody, logoParts, type Translate } from "./ui.ts";

const label = (id: string, offset: number, shown: boolean, text: string) =>
  `<text style="opacity:${shown ? 1 : 0}"><textPath href="#${id}" startOffset="${offset}">${text}</textPath></text>`;

export const trackArt = (id: string, cars: Car[], title?: string) => {
  const refs = TRACK.flatMap((lane, i) =>
    PARTS.map(
      (part) =>
        `<path id="${id}${i}${part}f" d="${lane[part].forward}"/><path id="${id}${i}${part}b" d="${lane[part].backward}"/>`,
    ),
  );
  const lanes = TRACK.flatMap((lane) => PARTS.map((part) => `<path d="${lane[part].forward}"/>`));
  const size = round(WIDTH * 0.62);
  const runners = cars.flatMap((car) =>
    PARTS.map((part) => {
      const at = pose(car, part);
      const [x, y] = (at?.head ?? [0, 0]).map(round);
      const badge = car.logo ? logoParts(car.logo) : null;
      const ref = `${id}${car.lane}${part}`;
      return `<g data-car style="--c:${car.color};--k:${car.ink}${at ? "" : ";display:none"}"><path d="${TRACK[car.lane]![part].forward}" stroke-dasharray="${at?.dash ?? "0 9999"}" stroke-dashoffset="${at?.shift ?? 0}"/>${label(`${ref}f`, at?.forwardOffset ?? 0, !at?.back, car.text)}${label(`${ref}b`, at?.backwardOffset ?? 0, !!at?.back, car.text)}${badge ? `<g transform="translate(${x} ${y})"${at?.head ? "" : ' style="display:none"'}><svg viewBox="${badge.viewBox}" x="${-size / 2}" y="${-size / 2}" width="${size}" height="${size}">${badge.body}</svg></g>` : ""}</g>`;
    }),
  );
  return `<svg class="track" viewBox="99 99 314 314" ${title ? `role="img" aria-label="${title}"` : 'aria-hidden="true"'}><defs>${refs.join("")}</defs><g class="lanes">${lanes.join("")}</g>${runners.join("")}</svg>`;
};

const ISO = "matrix(.866 .5 -.866 .5 0 0)";
const rect = (x: number, y: number, w: number, h: number, r: number, fill: string) =>
  `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${r}" fill="${fill}"/>`;

const raised = (id: string, height: number, side: string) =>
  `<g id="${id}" transform="translate(0 1)"><g transform="${ISO}">${side}</g></g>${Array.from({ length: height - 1 }, (_, i) => `<use href="#${id}" y="${i + 1}"/>`).join("")}`;

const slab = (id: string, y: number, height: number, top: string, side: string, inner = "") =>
  `<g transform="translate(180 ${y})">${raised(id, height, rect(0, 0, 300, 200, 20, side))}<g transform="${ISO}"><rect width="300" height="200" rx="20" fill="${top}" stroke="var(--iso-edge)"/>${inner}</g></g>`;

const rows = (x: number, widths: number[], ys: number[], fill: (index: number) => string) =>
  widths.map((width, i) => rect(x, ys[i]!, width, 5, 2.5, fill(i))).join("");

const screen = () => {
  const [side, line, strong] = ["var(--iso-side)", "var(--iso-line)", "var(--iso-strong)"];
  return [
    `<path d="M20 0H74V200H20A20 20 0 0 1 0 180V20A20 20 0 0 1 20 0Z" fill="${side}"/>`,
    ...[14, 22, 30].map((x) => `<circle cx="${x}" cy="14" r="2.6" fill="${line}"/>`),
    rows(13, [40, 32, 44, 36, 46, 30, 40], [34, 48, 62, 84, 98, 112, 126], (i) =>
      i === 4 ? strong : line,
    ),
    rect(134, 26, 70, 18, 9, side),
    rows(90, [112, 104, 70, 108, 114, 92, 50], [58, 69, 80, 98, 109, 120, 131], (i) =>
      i < 3 ? strong : line,
    ),
    rect(88, 166, 118, 20, 10, side),
    `<circle cx="196" cy="176" r="6.5" fill="${strong}"/>`,
    rect(220, 0, 1, 200, 0, "var(--iso-edge)"),
    ...[line, "#e0605a", "#e0605a", "#2fbf7a", "#2fbf7a", "#2fbf7a", "#2fbf7a", line].map(
      (fill, i) => rect(230, 26 + i * 11, 58, 8, 2, fill),
    ),
  ].join("");
};

const tiles = (y: number) => {
  const all = [
    ...Object.values(AGENTS),
    { logo: null, color: "var(--iso-more)", ink: "var(--f1)" },
  ];
  const drawn = all.map(({ logo, color, ink }, i) => {
    const [x, z] = [(i % 4) * 77.5, Math.floor(i / 4) * 105];
    const face = (fill: string) =>
      `<rect x="${x}" y="${z}" width="67.5" height="95" rx="15" style="fill:${fill}"/>`;
    const badge = logo ? logoParts(logo) : { viewBox: "0 0 16 16", body: iconBody("plus") };
    const paint = logo
      ? 'fill="currentColor"'
      : 'fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"';
    return `${raised(`t${i}`, 9, face(`color-mix(in srgb,${color} 66%,#000)`))}<g transform="${ISO}">${face(color)}<svg x="${x + 17}" y="${z + 31}" width="33" height="33" viewBox="${badge.viewBox}" style="color:${ink}" ${paint}>${badge.body}</svg></g>`;
  });
  return `<g transform="translate(180 ${y})">${drawn.join("")}</g>`;
};

export const layersArt = (t: Translate) => {
  const [step, height] = [150, 716];
  const logo = `<svg x="110" y="58" width="80" height="80" viewBox="99 99 314 314" fill="var(--on)">${MARK}</svg>`;
  const labels = [
    [t("macOS views", "macOS 视图"), t("Draw everything you see", "你看到的一切都由它画")],
    [t("Rust core", "Rust 核心"), t("Keeps every chat in sync", "同步所有对话")],
    [t("Daemon", "后台程序"), t("Work goes on with the window closed", "关掉窗口，活接着干")],
    [t("Your agents", "你的智能体"), t("The tools you have installed", "本机装好的工具")],
  ];
  return `<svg viewBox="0 0 446 ${height}" aria-hidden="true">${tiles(step * 3 + 4)}${slab("l2", step * 2 + 4, 14, "var(--iso-daemon)", "var(--iso-daemon-side)")}${slab("l1", step + 4, 14, "var(--f1)", "var(--iso-core-side)", logo)}${slab("l0", 4, 10, "var(--iso-window)", "var(--iso-window-side)", screen())}</svg><ol>${labels.map(([name, role], i) => `<li style="top:${round(((step * i + 158) / height) * 100)}%"><b>${name}</b><span>${role}</span></li>`).join("")}</ol>`;
};
