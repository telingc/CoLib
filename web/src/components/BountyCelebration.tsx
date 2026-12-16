import { celebrationColors } from "@/lib/memberColors";
import { useLayoutEffect, useRef } from "react";
import { seededRandom } from "@/lib/visualSeed";

// A pair of short ballistic sprays. Only transforms and opacity animate.
// The dialog's top layer keeps the streamers above the backdrop.
export function BountyCelebration({ color }: { color: string }) {
  const root = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const container = root.current;
    if (!container || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const random = seededRandom(238);
    const palette = [color, ...celebrationColors, "#ffc766", "#ff8668"];
    const pieces: Animation[] = [];
    // Keep both fans visible inside compact host panes and wide displays.
    const span = Math.min(container.clientWidth, 1050);
    const rise = Math.min(container.clientHeight * 0.92, 720);
    const count = span < 480 ? 38 : 64;
    for (let i = 0; i < count; ++i) {
      const particle = container.appendChild(document.createElement("i"));
      const fromLeft = i % 2 === 0;
      const direction = fromLeft ? 1 : -1;
      particle.style.left = "calc(50% - " + direction * span * 0.36 + "px)";
      particle.style.background = palette[i % palette.length];
      if (i % 5 === 0) {
        particle.style.borderRadius = "50%";
        particle.style.height = "7px";
      } else if (i % 4 === 0) {
        particle.style.height = "18px";
        particle.style.width = "4px";
      }
      const energy = 0.42 + random() * 0.58;
      const height = rise * energy;
      const distance = span * (random() * 0.88 - 0.14) * direction;
      const spin = random() * 840 - 420;
      const frames = Array.from({ length: 21 }, (_, step) => {
        const t = step / 20;
        const x = distance * (1 - (1 - t) ** 1.5);
        const y = 4 * height * (t * t - t);
        return {
          transform:
            "translate3d(" +
            x +
            "px, " +
            y +
            "px, 0) rotate(" +
            t * spin +
            "deg) rotateY(" +
            t * 900 +
            "deg)",
          opacity: Math.min(1, (1 - t) * 3),
        };
      });
      pieces.push(
        particle.animate(frames, {
          delay: 90 + random() * 170,
          duration: 1500 * Math.sqrt(energy) + random() * 155,
          fill: "both",
        }),
      );
    }
    return () => {
      pieces.forEach((a) => a.cancel());
      container.replaceChildren();
    };
  }, [color]);
  return <div ref={root} aria-hidden="true" className="bounty-burst" />;
}
