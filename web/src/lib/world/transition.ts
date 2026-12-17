import type { GraphLayout } from "../graphLayout";
import { project, type Camera, type Size } from "./camera";

export const reducedMotion = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

// At high zoom the live canvas may represent only a small region of the
// graph. Start at that intersection and leave the remaining chips visible.
// Both the clip edges and the bitmap move linearly with the same easing.
function projection(graph: HTMLElement | null, layout: GraphLayout, camera: Camera, size: Size) {
  const rect = graph?.getBoundingClientRect();
  if (!graph || !rect?.width || !rect.height) return;
  const stage = graph.querySelector(".graph-stage")?.getBoundingClientRect();
  if (!stage?.width || !stage.height) return;
  const sx = stage.width / layout.width / camera.scale;
  const sy = stage.height / layout.svgHeight / camera.scale;
  const tx = stage.left - (size.width / 2 - camera.x * camera.scale) * sx;
  const ty = stage.top - (size.height / 2 - camera.y * camera.scale) * sy;
  // The overscan gutter may shrink while a zoom settles. Only the actual
  // screen rectangle is guaranteed to be covered throughout the switch.
  const left = Math.max(0, rect.left, tx);
  const top = Math.max(0, rect.top, ty);
  const right = Math.min(size.width, rect.right, tx + size.width * sx);
  const bottom = Math.min(size.height, rect.bottom, ty + size.height * sy);
  if (right - left < 16 || bottom - top < 16) return;
  const inset = [top, size.width - right, size.height - bottom, left]
    .map((v) => v + "px")
    .join(" ");
  return { stage, sx, sy, tx, ty, inset };
}

// The SVG can stretch or center a short graph inside its scroller. Project
// the map back to the rendered stage. Animate only compositor
// properties, never regenerate terrain or reroute edges during the switch.
export function switchView(
  root: HTMLElement,
  graph: HTMLElement | null,
  layout: GraphLayout,
  camera: Camera,
  size: Size,
  closing: boolean,
  finish: () => void,
) {
  if (reducedMotion() || !root.animate) {
    finish();
    return null;
  }
  const projected = projection(graph, layout, camera, size);
  const animations: Animation[] = [];
  const timing: KeyframeAnimationOptions = {
    direction: closing ? "reverse" : "normal",
    duration: projected ? (closing ? 265 : 335) : 145,
    easing: closing ? "cubic-bezier(.62,0,.84,.62)" : "cubic-bezier(.16,.38,.28,1)",
    fill: "both",
  };
  const play = (element: Element, frames: Keyframe[]) => {
    const animation = element.animate(frames, timing);
    animations.push(animation);
    return animation;
  };
  const world = root.querySelector("[data-world-surface]");
  if (projected && world && graph) {
    const { stage, sx, sy, tx, ty, inset } = projected;
    const anchors = Array.from(root.querySelectorAll<HTMLElement>("[data-world-id]"), (anchor) => {
      const point = layout.positioned[anchor.dataset.worldId!];
      const { x, y } = project(point, camera, size);
      const label = anchor.querySelector<HTMLElement>("[data-world-label]");
      const bounds = label?.getBoundingClientRect();
      const dx = stage.left + (point.x * stage.width) / layout.width - x;
      const dy = stage.top + (point.y * stage.height) / layout.svgHeight - y;
      return { anchor, dx, dy, label, bounds, x, y };
    });
    play(root, [
      { clipPath: "inset(" + inset + " round 8px)" },
      { clipPath: "inset(0px 0px 0px 0px round 0px)" },
    ]);
    play(world, [
      { transform: "matrix(" + [sx, 0, 0, sy, tx, ty].join(",") + ")", opacity: 0.1 },
      { transform: "matrix(1,0,0,1,0,0)", opacity: 1 },
    ]);
    // Anchor the entire hit target and its badge to the moving building.
    // Labels slide into place separately and stay at native text resolution.
    const translate = (element: Element, x: number, y: number) =>
      play(element, [{ transform: "translate(" + x + "px," + y + "px)" }, { transform: "none" }]);
    for (const { anchor, dx, dy, label, bounds, x, y } of anchors) {
      translate(anchor, dx, dy);
      if (label && bounds)
        translate(label, x - bounds.left - bounds.width / 2, y - bounds.top - bounds.height / 2);
    }
    for (const control of root.querySelectorAll("[data-world-control]")) {
      play(control, [{ opacity: 0 }, { opacity: 0, offset: 0.68 }, { opacity: 1 }]);
    }
  } else {
    play(root, [{ opacity: 0 }, { opacity: 1 }]);
  }
  const lead = animations[0];
  function cancel() {
    lead.onfinish = null;
    for (const animation of animations) animation.cancel();
  }
  lead.onfinish = () => {
    if (!closing) cancel();
    finish();
  };
  // If M/Esc arrives during entry, run the same animations backwards.
  // Re-measuring a moving label gives the wrong starting point. Reversing
  // from exactly zero would also rewind to the *end* per Web Animations.
  function reverse(done: () => void) {
    if (reducedMotion() || !Number(lead.currentTime)) {
      cancel();
      done();
      return;
    }
    lead.onfinish = done;
    for (const animation of animations) animation.reverse();
  }
  return { cancel, reverse };
}
