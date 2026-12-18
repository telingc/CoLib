import lightIcon from "../colib.svg?inline";
import darkIcon from "../colib-dark.svg?inline";

// A favicon can be rasterized in a different theme from its enclosing MCP tab.
// Select actual artwork here instead of relying on a media query inside an SVG.
export const systemTheme = matchMedia("(prefers-color-scheme: dark)");

export function setPageTheme(dark: boolean) {
  document.documentElement.classList.toggle("dark", dark);
  const icon = document.querySelector<HTMLLinkElement>('link[rel="icon"]');
  const href = dark ? darkIcon : lightIcon;
  if (icon && icon.href !== href) icon.href = href;
}

export function followSystemTheme() {
  const sync = () => setPageTheme(systemTheme.matches);
  sync();
  systemTheme.addEventListener("change", sync);
  return () => systemTheme.removeEventListener("change", sync);
}
