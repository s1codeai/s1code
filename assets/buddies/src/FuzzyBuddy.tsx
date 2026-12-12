"use client";
import { useEffect, useLayoutEffect, type CSSProperties, useRef } from "react";
import { paint, rng, shapes, type Buddy, type Socket } from "./fiber";

import "./eyes.css";

export interface FuzzyBuddyProps {
  shape: Buddy;
  pile?: number;
  resolution?: number;
  still?: boolean;
  label?: string;
  className?: string;
  originalShadows?: boolean;
}

const travel = (100 * 0.34) / (2 * 0.55);
function Eye({ socket }: { socket: Socket }) {
  const [cx, cy, radius, lookX, lookY] = socket;
  const pos = {
    left: (cx - radius) / 2.4 + "%",
    top: (cy - radius) / 2.4 + "%",
    width: radius / 1.2 + "%",
    zIndex: Math.round(radius),
    "--x": lookX * travel + "%",
    "--y": lookY * travel + "%",
  } as CSSProperties;
  return (
    <span className="optic" style={pos}>
      <span className="white" />
      <span className="iris" />
    </span>
  );
}

export function FuzzyBuddy({
  shape,
  pile = 8.5,
  resolution = 600,
  still = false,
  className,
  originalShadows = false,
  label,
}: FuzzyBuddyProps) {
  const host = useRef<HTMLSpanElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const node = useRef<HTMLSpanElement>(null);
  const eyes = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    if (canvas.current) paint(canvas.current, shape, pile, resolution, originalShadows);
  }, [shape, pile, resolution, originalShadows]);

  useEffect(() => {
    const root = host.current!,
      body = node.current!,
      face = eyes.current!;
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    const lids = Array.from(face.querySelectorAll<HTMLSpanElement>(".optic"));
    const pupils = Array.from(face.querySelectorAll<HTMLSpanElement>(".iris"));
    const sockets = shapes[shape].eyes;
    let focus = 0,
      frame = 0,
      visible = false,
      clock = 0,
      last = 0;
    let gx = 0,
      gy = 0,
      x = 0,
      y = 0,
      vx = 0,
      vy = 0,
      press = 0,
      speed = 0,
      over = false;
    const random = rng(shapes[shape].seed + 192);
    let blink = 1.7 + random() * 3.9,
      idle = 1 + random() * 2,
      wink = -2;
    const close = (elapsed: number) =>
      elapsed > 0 && elapsed < 0.195 ? 1 - 0.91 * Math.sin((elapsed * Math.PI) / 0.195) : 1;
    function tick(now: number) {
      const dt = last ? Math.min(0.033, (now - last) * 0.001) : 0;
      last = now;
      clock += dt;
      if (clock > idle && !over) {
        gx = (random() - 0.5) * 1.05;
        gy = (random() - 0.5) * 0.57;
        idle = clock + 1.7 + random() * 2.8;
      }
      if (clock > blink + 0.3) blink = clock + 2.4 + random() * 4;
      vx += (98 * (gx - x) - 17 * vx) * dt;
      vy += (98 * (gy - y) - 17 * vy) * dt;
      x += vx * dt;
      y += vy * dt;
      speed -= dt * (246 * press + 13 * speed);
      press += speed * dt;
      const lift = Math.sin(1.23 * clock + shapes[shape].seed);
      body.style.transform =
        "translate(" +
        x * 1.15 +
        "%," +
        (1.4 * lift + y * 0.75) +
        "%) rotate(" +
        x * 3 +
        "deg) scale(" +
        (1 + press * 0.07) +
        "," +
        (1 - press * 0.09) +
        ")";
      focus += ((over ? 1 : 0) - focus) * (1 - Math.exp(-dt * 12));
      const reach = Math.max(1, Math.hypot(x, y));
      for (let i = 0; i < lids.length; i++) {
        const open = Math.min(close(clock - blink), i === lids.length - 1 ? close(clock - wink) : 1);
        lids[i].style.transform = open === 1 ? "" : "scaleY(" + open + ")";
        const [, , , restX, restY] = sockets[i];
        const weight = 1 - 0.8 * focus;
        const dx = restX * weight + (x / reach) * (0.58 + 0.28 * focus);
        const dy = restY * weight + (y / reach) * (0.58 + 0.28 * focus);
        const scale = travel / Math.max(1, Math.hypot(dx, dy));
        pupils[i].style.transform = "translate(" + dx * scale + "%," + dy * scale + "%)";
      }
      frame = requestAnimationFrame(tick);
    }
    function sync() {
      if (still || reduced.matches || !visible || document.hidden) {
        cancelAnimationFrame(frame);
        last = frame = 0;
        body.style.transform = "";
        for (const el of [...lids, ...pupils]) el.style.transform = "";
      } else if (!frame) frame = requestAnimationFrame(tick);
    }
    function point(e: PointerEvent) {
      if (!frame || e.pointerType === "touch") return;
      const b = root.getBoundingClientRect();
      over = true;
      gx = ((e.clientX - b.left) / b.width) * 2 - 1;
      gy = ((e.clientY - b.top) / b.height) * 2 - 1;
    }
    function leave() {
      gx = gy = 0;
      over = false;
      idle = clock + 0.9;
    }
    function touch() {
      if (frame) {
        press = 1;
        speed = 0;
        wink = clock + 0.09;
      }
    }
    const observer = new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting;
      sync();
    });
    observer.observe(root);
    root.addEventListener("pointermove", point);
    root.addEventListener("pointerleave", leave);
    root.addEventListener("pointerdown", touch);
    document.addEventListener("visibilitychange", sync);
    reduced.addEventListener("change", sync);
    return () => {
      visible = false;
      sync();
      observer.disconnect();
      root.removeEventListener("pointermove", point);
      root.removeEventListener("pointerleave", leave);
      root.removeEventListener("pointerdown", touch);
      document.removeEventListener("visibilitychange", sync);
      reduced.removeEventListener("change", sync);
    };
  }, [shape, still]);
  return (
    <span
      ref={host}
      className={className}
      role="img"
      aria-label={label ?? shapes[shape].name}
      style={{ display: "block", position: "relative", aspectRatio: "1", touchAction: "manipulation" }}
    >
      <span ref={node} style={{ position: "absolute", inset: 0, transformOrigin: "50% 67%" }}>
        <canvas ref={canvas} aria-hidden="true" style={{ width: "100%", height: "100%", display: "block" }} />
        <span
          ref={eyes}
          aria-hidden="true"
          className="s1-gaze"
          data-original={originalShadows || undefined}
          style={{ "--dye": shapes[shape].dye } as CSSProperties}
        >
          {shapes[shape].eyes.map((socket, i) => (
            <Eye key={i} socket={socket} />
          ))}
        </span>
      </span>
    </span>
  );
}
