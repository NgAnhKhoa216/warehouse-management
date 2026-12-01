import { create } from "zustand";
import { ApiError, call, errorMessage, setUnauthorizedHandler } from "@/lib/api";
import type { User } from "@/types";

type Company = { name?: string; address?: string; phone?: string; tax_id?: string };

type AuthState = {
  loading: boolean;
  needsSetup: boolean;
  user: User | null;
  company: Company;
  version: string;
  error: string | null;
  errorCode: string | null;
  refresh: () => Promise<void>;
  setUser: (u: User | null) => void;
  logout: () => Promise<void>;
  can: (perm: string) => boolean;
};

export const useAuth = create<AuthState>((set, get) => ({
  loading: true,
  needsSetup: false,
  user: null,
  company: {},
  version: "",
  error: null,
  errorCode: null,
  refresh: async () => {
    try {
      const s = await callWhenReady<{ needs_setup: boolean; user: User | null; company: Company; version: string }>("app.status");
      set({ loading: false, needsSetup: s.needs_setup, user: s.user, company: s.company ?? {}, version: s.version, error: null });
    } catch (e) {
      set({ loading: false, error: errorMessage(e), errorCode: e instanceof ApiError ? e.code : null });
    }
  },
  setUser: (u) => set({ user: u, needsSetup: false }),
  logout: async () => {
    await call("auth.logout").catch(() => undefined);
    set({ user: null });
  },
  can: (perm) => !!get().user?.permissions.includes(perm),
}));

// The desktop shell connects to PostgreSQL in the background; wait for it (up to ~20 s).
async function callWhenReady<T>(method: string): Promise<T> {
  for (let i = 0; ; i++) {
    try {
      return await call<T>(method);
    } catch (e) {
      if (!(e instanceof ApiError && e.code === "STARTING") || i >= 40) throw e;
      await new Promise((r) => setTimeout(r, 500));
    }
  }
}

setUnauthorizedHandler(() => useAuth.setState({ user: null }));

export const useCan = (perm: string) => useAuth((s) => !!s.user?.permissions.includes(perm));
