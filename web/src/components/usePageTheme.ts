import { useLayoutEffect, useState } from "react";
import { setPageTheme, systemTheme } from "@/lib/pageTheme";

// An explicit host theme (or a manual preview choice) takes precedence over
// OS settings. Follow the OS only while no such preference has been supplied.
export function usePageTheme() {
  const [override, setOverride] = useState<boolean>();
  const [systemDark, setSystemDark] = useState(systemTheme.matches);
  const dark = override ?? systemDark;
  useLayoutEffect(() => {
    if (override !== undefined) return;
    const sync = () => setSystemDark(systemTheme.matches);
    systemTheme.addEventListener("change", sync);
    return () => systemTheme.removeEventListener("change", sync);
  }, [override]);
  useLayoutEffect(() => setPageTheme(dark), [dark]);
  return [dark, setOverride] as const;
}
