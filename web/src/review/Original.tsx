import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  ChevronLeft,
  ChevronRight,
  Files,
  ImagePlus,
  RotateCw,
  Scan,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import type { Source } from "./local";

function Tool({
  label,
  onClick,
  disabled,
  children,
}: {
  label: string;
  onClick: () => void;
  disabled?: boolean;
  children: ReactNode;
}) {
  return (
    <Button
      variant="ghost"
      title={label}
      aria-label={label}
      size="icon-sm"
      disabled={disabled}
      onClick={onClick}
    >
      {children}
    </Button>
  );
}

function Photo({ source, pick }: { source: Source; pick: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  const [space, setSpace] = useState([0, 0]);
  const [photo, setPhoto] = useState([0, 0]);
  const [turns, setTurns] = useState(0);
  const [zoom, setZoom] = useState(1);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const node = box.current;
    if (!node) return;
    const observer = new ResizeObserver(() => setSpace([node.clientWidth, node.clientHeight]));
    observer.observe(node);
    return () => observer.disconnect();
  }, []);
  const [w, h] = turns % 2 ? [photo[1], photo[0]] : photo;
  const fit = w && h ? Math.max(0, Math.min((space[0] - 32) / w, (space[1] - 32) / h)) : 0;
  const ratio = zoom * fit;
  const drag = useRef<{ x: number; y: number } | null>(null);
  return (
    <>
      <div
        ref={box}
        tabIndex={0}
        aria-label="手写原图"
        className="paper-grid min-h-0 flex-1 overflow-auto"
        onPointerDown={(event) => {
          if (event.pointerType !== "mouse" || zoom === 1 || event.button !== 0 || failed) return;
          const node = event.currentTarget;
          node.setPointerCapture(event.pointerId);
          drag.current = { x: event.clientX + node.scrollLeft, y: event.clientY + node.scrollTop };
        }}
        onPointerMove={(event) => {
          if (!drag.current || !event.currentTarget.hasPointerCapture(event.pointerId)) return;
          event.currentTarget.scrollTo(
            drag.current.x - event.clientX,
            drag.current.y - event.clientY,
          );
        }}
        onLostPointerCapture={() => {
          drag.current = null;
        }}
      >
        {failed ? (
          <div className="grid h-full place-items-center p-4 text-center">
            <Button variant="outline" size="sm" onClick={pick}>
              未能读取原图，重新选择
            </Button>
          </div>
        ) : (
          <div
            className="grid min-h-full min-w-full place-items-center overflow-clip"
            style={{
              width: w * ratio + 24,
              height: h * ratio + 24,
              cursor: zoom > 1 ? "grab" : "auto",
            }}
          >
            <div className="relative" style={{ width: w * ratio, height: h * ratio }}>
              <img
                draggable={false}
                alt={source.name}
                src={source.uri}
                onError={() => setFailed(true)}
                onLoad={(e) =>
                  setPhoto([e.currentTarget.naturalWidth, e.currentTarget.naturalHeight])
                }
                className="absolute top-1/2 left-1/2 max-w-none select-none bg-white shadow-md"
                style={{
                  width: photo[0] * ratio,
                  height: photo[1] * ratio,
                  transform: "translate(-50%, -50%) rotate(" + turns * 90 + "deg)",
                }}
              />
            </div>
          </div>
        )}
      </div>
      {!failed && (
        <div className="flex items-center justify-center gap-1 border-t py-1">
          <Tool label="缩小" disabled={zoom <= 1} onClick={() => setZoom(zoom - 0.5)}>
            <ZoomOut />
          </Tool>
          <span aria-label="缩放比例" className="min-w-12 text-center text-xs tabular-nums">
            {Math.round(zoom * 100)}%
          </span>
          <Tool label="放大" disabled={zoom >= 6} onClick={() => setZoom(zoom + 0.5)}>
            <ZoomIn />
          </Tool>
          <Tool label="适合窗口" onClick={() => setZoom(1)}>
            <Scan />
          </Tool>
          <Tool label="顺时针旋转" onClick={() => setTurns((turns + 1) % 4)}>
            <RotateCw />
          </Tool>
        </div>
      )}
    </>
  );
}

export function Original({
  sources,
  current,
  select,
  pick,
}: {
  sources: Source[];
  current: number;
  select: (index: number) => void;
  pick: () => void;
}) {
  const item = sources[current];
  return (
    <section aria-label="原件" className="review-sheet">
      <div className="review-tools">
        <Button
          size="sm"
          variant="ghost"
          onClick={pick}
          className="min-w-0 shrink px-1.5"
          title={item?.name}
        >
          <Files className="shrink-0" />
          <span className="truncate">{item?.name || "手写原件"}</span>
        </Button>
        {sources.length > 1 && (
          <div className="ml-auto flex shrink-0 items-center gap-1">
            <Tool label="上一张" disabled={!current} onClick={() => select(current - 1)}>
              <ChevronLeft />
            </Tool>
            <span className="text-xs tabular-nums">
              {current + 1} / {sources.length}
            </span>
            <Tool
              label="下一张"
              disabled={current === sources.length - 1}
              onClick={() => select(current + 1)}
            >
              <ChevronRight />
            </Tool>
          </div>
        )}
      </div>
      {!item ? (
        <div className="paper-grid grid min-h-0 flex-1 place-items-center px-3 text-center">
          <div className="space-y-2.5">
            <Button size="sm" variant="outline" onClick={pick}>
              <ImagePlus />
              选择原件
            </Button>
            <p className="text-xs text-muted-foreground">拖入多张照片，或自己的手写 PDF</p>
          </div>
        </div>
      ) : /\.pdf$/i.test(item.name) ? (
        <object
          key={item.uri}
          type="application/pdf"
          data={item.uri}
          aria-label="手写 PDF"
          className="min-h-0 w-full flex-1"
        >
          <p className="p-4 text-sm">此浏览器无法预览，请用本机阅读器打开原件对照。</p>
        </object>
      ) : (
        <Photo key={item.uri} source={item} pick={pick} />
      )}
    </section>
  );
}
