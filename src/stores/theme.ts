import { create } from "zustand";

type Mode = "light" | "dark" | "system";
type ThemeState = { mode: Mode; resolved: "light" | "dark"; setMode: (m: Mode) => void };

const media = typeof window !== "undefined" ? window.matchMedia("(prefers-color-scheme: dark)") : null;
const resolve = (m: Mode): "light" | "dark" => (m === "system" ? (media?.matches ? "dark" : "light") : m);
const apply = (r: "light" | "dark") => document.documentElement.classList.toggle("dark", r === "dark");

function initial(): Mode {
  try {
    const v = localStorage.getItem("wms.theme");
    if (v === "light" || v === "dark" || v === "system") return v;
  } catch {
    /* storage unavailable */
  }
  return "system";
}

export const useTheme = create<ThemeState>((set) => {
  const mode = initial();
  const resolved = resolve(mode);
  if (typeof document !== "undefined") apply(resolved);
  media?.addEventListener("change", () => {
    const m = useTheme.getState().mode;
    if (m === "system") {
      const r = resolve(m);
      apply(r);
      set({ resolved: r });
    }
  });
  return {
    mode,
    resolved,
    setMode: (m) => {
      try {
        localStorage.setItem("wms.theme", m);
      } catch {
        /* ignore */
      }
      const r = resolve(m);
      apply(r);
      set({ mode: m, resolved: r });
    },
  };
});
