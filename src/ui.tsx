// Small building blocks in the demo's style: toasts, bottom sheet, numpad, chips, tabs.
import { createContext, useContext, useEffect, useRef, useState } from "react";
import { create } from "zustand";
import { call, errorMessage } from "@/lib/api";
import { fmt, round3 } from "@/lib/kho";
import type { Employee, Location, Product, User } from "@/types";

// ---------- app context (reference data loaded once after login) ----------
export type AppData = {
  user: User;
  products: Product[];
  /** Central warehouse and sales areas. */
  locations: Location[];
  /** Other branches (borrow / lend). */
  branches: Location[];
  employees: Employee[];
  reloadRefs: () => Promise<void>;
  can: (perm: string) => boolean;
};
export const AppCtx = createContext<AppData | null>(null);
export const useApp = () => useContext(AppCtx)!;
export const khoTong = (locs: Location[]) => locs.find((l) => l.loai === "KHO_TONG")!;

// ---------- toasts ----------
type Toast = { id: number; text: string; kind: "ok" | "err" };
const useToasts = create<{ items: Toast[] }>(() => ({ items: [] }));
let seq = 0;
export function toast(text: string, kind: "ok" | "err" = "ok") {
  const id = ++seq;
  useToasts.setState((s) => ({ items: [...s.items, { id, text, kind }] }));
  setTimeout(() => useToasts.setState((s) => ({ items: s.items.filter((t) => t.id !== id) })), kind === "err" ? 6000 : 3200);
}
export const toastError = (e: unknown) => toast(errorMessage(e), "err");

export function Toasts() {
  const items = useToasts((s) => s.items);
  return (
    <div className="toasts" role="status" aria-live="polite">
      {items.slice(-3).map((t) => (
        <div key={t.id} className={`toast toast-${t.kind}`}>{t.text}</div>
      ))}
    </div>
  );
}

// ---------- data loading ----------
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function useLoad<T = any>(fn: () => Promise<T>, deps: unknown[]) {
  const [state, setState] = useState<{ data: T | null; loading: boolean; error: string | null }>({ data: null, loading: true, error: null });
  const [tick, setTick] = useState(0);
  useEffect(() => {
    let alive = true;
    setState((s) => ({ ...s, loading: true }));
    fn().then(
      (data) => alive && setState({ data, loading: false, error: null }),
      (e) => alive && setState({ data: null, loading: false, error: errorMessage(e) }),
    );
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [...deps, tick]);
  return { ...state, reload: () => setTick((t) => t + 1) };
}

/** RPC that returns rows. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export const rows = <T = any,>(method: string, params: Record<string, unknown> = {}) => call<T[]>(method, params);

// ---------- layout pieces ----------
export const Empty = ({ children }: { children: React.ReactNode }) => <div className="empty">{children}</div>;

type Opt<V> = { value: V; label: React.ReactNode; sub?: string; disabled?: boolean };
export function Chips<V extends string | number | null>({ options, value, onChange, label }: { options: Opt<V>[]; value: V; onChange: (v: V) => void; label: string }) {
  return (
    <div className="chips" role="radiogroup" aria-label={label}>
      {options.map((o) => (
        <button key={String(o.value)} type="button" role="radio" aria-checked={value === o.value} disabled={o.disabled}
          className={value === o.value ? "chip is-on" : "chip"} onClick={() => onChange(o.value)}>
          {o.label}
          {o.sub && <small>{o.sub}</small>}
        </button>
      ))}
    </div>
  );
}

export function Tabs<V extends string>({ tabs, value, onChange }: { tabs: { value: V; label: string }[]; value: V; onChange: (v: V) => void }) {
  return (
    <div className="tabs" role="tablist">
      {tabs.map((t) => (
        <button key={t.value} role="tab" aria-selected={value === t.value} className={value === t.value ? "tab is-on" : "tab"} onClick={() => onChange(t.value)}>
          {t.label}
        </button>
      ))}
    </div>
  );
}

export function Field({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <label className="field">
      <span className="field-label">{label}</span>
      {children}
    </label>
  );
}

export function Sheet({ open, onClose, title, tone, children }: { open: boolean; onClose: () => void; title: string; tone?: string; children: React.ReactNode }) {
  useEffect(() => {
    if (!open) return;
    const k = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [open, onClose]);
  if (!open) return null;
  return (
    <div className="sheet-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className={`sheet ${tone ? "tone-" + tone : ""}`} role="dialog" aria-modal="true" aria-label={title}>
        <div className="sheet-head">
          <h2>{title}</h2>
          <button className="icon-btn" onClick={onClose} aria-label="Đóng">✕</button>
        </div>
        {children}
      </div>
    </div>
  );
}

function Numpad({ value, onChange, onEnter, allowDecimal }: { value: string; onChange: (v: string) => void; onEnter: () => void; allowDecimal: boolean }) {
  const press = (k: string) => {
    if (k === "⌫") return onChange(value.slice(0, -1));
    if (k === ".") return !allowDecimal || value.includes(".") ? undefined : onChange((value || "0") + ".");
    if (value === "0") return onChange(k);
    if (value.length < 9) onChange(value + k);
  };
  const ref = useRef(press);
  ref.current = press;
  const enter = useRef(onEnter);
  enter.current = onEnter;
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement).tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
      if (/^[0-9]$/.test(e.key)) ref.current(e.key);
      else if (e.key === "." || e.key === ",") ref.current(".");
      else if (e.key === "Backspace") ref.current("⌫");
      else if (e.key === "Enter") enter.current();
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, []);
  return (
    <div className="numpad">
      {["7", "8", "9", "4", "5", "6", "1", "2", "3", allowDecimal ? "." : "", "0", "⌫"].map((k) =>
        k === "" ? <span key="gap" /> : (
          <button key={k} type="button" className={k === "⌫" ? "key key-del" : "key"} onClick={() => press(k)} aria-label={k === "⌫" ? "Xoá" : k}>{k}</button>
        ),
      )}
    </div>
  );
}

/** Quantity entry sheet. `limit` = what is on hand; `soft` lets the user go over it (stock goes negative). */
export function QtySheet({ product, initial, ton, limit, soft = false, tone, actionLabel, onSubmit, onClose, allowZero = false }: {
  product: Product | null;
  initial?: number | null;
  ton?: number | null;
  limit?: number | null;
  soft?: boolean;
  tone?: string;
  actionLabel: string;
  onSubmit: (q: number) => void;
  onClose: () => void;
  allowZero?: boolean;
}) {
  const [v, setV] = useState("");
  useEffect(() => {
    if (product) setV(initial != null ? String(initial) : "");
  }, [product, initial]);
  if (!product) return null;
  const q = Number(v || 0);
  const over = limit != null && q > limit;
  const ok = (allowZero ? v !== "" : q > 0) && (!over || soft);
  const add = (n: number) => setV(String(round3(q + n)));
  const submit = () => ok && onSubmit(q);
  return (
    <Sheet open onClose={onClose} title={product.ten_hang} tone={tone}>
      <div className="qty-body">
        <div className="qty-meta">
          <span>{product.ma_hang}</span>
          {ton != null && <span>Đang có <b>{fmt(ton)}</b> {product.don_vi_tinh}</span>}
        </div>
        <output className={`qty-display ${over ? (soft ? "is-soft" : "is-over") : ""}`} aria-live="polite">
          {v || "0"}<small>{product.don_vi_tinh}</small>
        </output>
        <p className={`qty-hint ${soft ? "is-soft" : ""}`}>
          {over ? (soft ? `Vượt số đang có (${fmt(limit)}). Vẫn ghi được, tồn sẽ âm ${fmt(round3(q - limit!))}.` : `Vượt số đang có (${fmt(limit)}). Nhập số nhỏ hơn.`) : " "}
        </p>
        <div className="quick-add">
          {[1, 5, 10, 24].map((n) => <button key={n} type="button" onClick={() => add(n)}>+{n}</button>)}
          {limit != null && limit > 0 && <button type="button" onClick={() => setV(String(limit))}>Tất cả</button>}
        </div>
        <Numpad value={v} onChange={setV} onEnter={submit} allowDecimal={["kg", "lít", "l", "g"].includes(product.don_vi_tinh.toLowerCase())} />
        <button className="btn btn-primary btn-xl" disabled={!ok} onClick={submit}>{actionLabel}</button>
      </div>
    </Sheet>
  );
}

/** Stock list of one location. */
export function StockList({ items, empty }: { items: { product_id: number; ten_hang: string; ma_hang?: string; don_vi_tinh: string; so_luong_ton: number }[]; empty: string }) {
  if (!items.length) return <Empty>{empty}</Empty>;
  return (
    <ul className="stock-list">
      {items.map((s) => (
        <li key={s.product_id} className={s.so_luong_ton === 0 ? "is-zero" : ""}>
          <span>{s.ten_hang} {s.ma_hang && <small className="muted">{s.ma_hang}</small>}</span>
          <b className={s.so_luong_ton < 0 ? "neg" : ""}>{fmt(s.so_luong_ton)} <small>{s.don_vi_tinh}</small></b>
        </li>
      ))}
    </ul>
  );
}
