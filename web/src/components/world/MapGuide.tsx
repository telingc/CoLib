import { useLayoutEffect, useRef } from "react";
import { Map as MapIcon, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { Art } from "@/lib/world/art";
import { paintRoadLegend } from "@/lib/world/roads";

const symbols = [
  ["castle-blue", "概念建筑", "已有 Wiki 笔记"],
  ["ruin", "迷雾废墟", "查看待补充的概念"],
  ["wikilink", "小径与木桥", "共用道路，选中后高亮直接关联"],
  ["section", "石板路", "引用同一章或节"],
  ["gap", "踏脚石", "指向知识缺口"],
] as const;

const shortcuts = [
  ["查找", "/"],
  ["选择地标", "方向键"],
  ["打开详情", "Enter"],
  ["切换名称", "L"],
  ["重置视角", "Home"],
  ["切回看板", "M"],
] as const;

export function MapGuide({ art, dark, onClose }: { art: Art; dark: boolean; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const legend = useRef<HTMLCanvasElement>(null);

  useLayoutEffect(() => {
    dialog.current?.showModal();
  }, []);
  useLayoutEffect(() => {
    // Use the same sprites and road brush as the actual scene, including
    // the low-capability fallback when image decoding is unavailable.
    const ctx = legend.current!.getContext("2d")!;
    ctx.setTransform(2, 0, 0, 2, 0, 0);
    ctx.clearRect(0, 0, 60, 40 * symbols.length);
    symbols.forEach(([key], i) => {
      const y = i * 40 + 20;
      if (key === "castle-blue" || key === "ruin") {
        const sprite = art[key];
        if (sprite) {
          const w = key === "ruin" ? 35 : 44;
          const h = (w * sprite.height) / sprite.width;
          sprite.draw(ctx, 30 - w / 2, y - h / 2, w, h);
        } else {
          ctx.beginPath();
          ctx.arc(30, y, 8, 0, Math.PI * 2);
          ctx.fillStyle = key === "ruin" ? "#e9a85b" : "#184452";
          ctx.fill();
        }
      } else {
        ctx.save();
        ctx.translate(0, y);
        paintRoadLegend(ctx, key, dark);
        ctx.restore();
      }
    });
  }, [art, dark]);

  return (
    <dialog
      ref={dialog}
      className="world-scroll m-auto max-h-[calc(100dvh-28px)] w-[min(384px,calc(100%-24px))] overflow-auto overscroll-contain rounded-2xl border border-border/70 bg-background text-foreground shadow-2xl backdrop:bg-[#0c253c]/45"
      aria-labelledby="map-guide-title"
      onClose={onClose}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "?" || e.key === "？") dialog.current?.close();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) dialog.current?.close();
      }}
    >
      <div className="space-y-3 p-4 text-xs">
        <div className="flex items-center justify-between">
          <h2 id="map-guide-title" className="flex items-center gap-2 text-sm font-semibold">
            <MapIcon className="size-4" />
            地图指南
          </h2>
          <Button
            size="icon-xs"
            variant="ghost"
            aria-label="关闭地图指南"
            onClick={() => dialog.current?.close()}
          >
            <X />
          </Button>
        </div>
        <p className="leading-5 text-muted-foreground">
          地标与图谱位置一致，越靠上越新。名称旁的色点代表贡献成员。
        </p>
        <div className="grid grid-cols-[60px_1fr] items-center gap-3">
          <canvas
            ref={legend}
            aria-hidden="true"
            width={120}
            height={80 * symbols.length}
            className="w-[60px] rounded-xl bg-[#87d3d4] dark:bg-[#193c58]"
          />
          <dl>
            {symbols.map(([key, title, description]) => (
              <div key={key} className="flex h-10 items-center gap-2">
                <dt className="w-14 shrink-0 font-medium">{title}</dt>
                <dd className="text-muted-foreground">{description}</dd>
              </div>
            ))}
          </dl>
        </div>
        <div className="grid grid-cols-2 gap-x-6 gap-y-2 border-t pt-3">
          {shortcuts.map(([text, key]) => (
            <div key={key} className="flex items-center justify-between">
              <span>{text}</span>
              <kbd className="min-w-5 rounded border bg-muted px-1.5 text-center font-sans text-[11px] leading-5">
                {key}
              </kbd>
            </div>
          ))}
        </div>
        <p className="leading-5 text-muted-foreground">
          点底部成员名突出其参与的笔记，再点一次恢复全图。拖动画面平移，用滚轮或双指缩放。按 Esc
          逐层返回。
        </p>
      </div>
    </dialog>
  );
}
