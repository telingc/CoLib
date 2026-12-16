import { Columns2, Maximize2, Minimize2, Rows2 } from "lucide-react";
import { Button } from "./ui/button";

export interface HostDisplay {
  displayMode?: "inline" | "fullscreen" | "pip";
  availableDisplayModes?: ("inline" | "fullscreen" | "pip")[];
}

export function DisplayModeButton({
  host,
  wide,
  onSwitch,
}: {
  host: HostDisplay;
  wide: boolean;
  onSwitch: (mode: "inline" | "fullscreen" | undefined) => void;
}) {
  const full = host.displayMode === "fullscreen";
  const mode = full ? "inline" : "fullscreen";
  const native = host.availableDisplayModes?.includes(mode);
  const label = native ? (full ? "退出全屏" : "全屏查看") : wide ? "切换单栏阅读" : "切换双栏阅读";
  const Icon = native ? (full ? Minimize2 : Maximize2) : wide ? Rows2 : Columns2;
  return (
    <Button
      type="button"
      variant="ghost"
      size="icon-xs"
      title={label}
      aria-label={label}
      className={native ? "text-muted-foreground" : "hidden text-muted-foreground lg:inline-flex"}
      onClick={() => onSwitch(native ? mode : undefined)}
    >
      <Icon className="size-3.5" />
    </Button>
  );
}
