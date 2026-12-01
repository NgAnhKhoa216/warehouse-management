const nf = new Intl.NumberFormat("vi-VN", { maximumFractionDigits: 3 });
const mf = new Intl.NumberFormat("vi-VN", { maximumFractionDigits: 0 });
const mf2 = new Intl.NumberFormat("vi-VN", { minimumFractionDigits: 0, maximumFractionDigits: 2 });

export type Num = number | string | null | undefined;

export function toNum(v: Num): number {
  if (v === null || v === undefined || v === "") return 0;
  const n = typeof v === "number" ? v : Number(v);
  return Number.isFinite(n) ? n : 0;
}

export const qty = (v: Num) => (v === null || v === undefined || v === "" ? "" : nf.format(toNum(v)));
export const money = (v: Num) => (v === null || v === undefined || v === "" ? "" : mf.format(toNum(v)));
export const price = (v: Num) => (v === null || v === undefined || v === "" ? "" : mf2.format(toNum(v)));

export function date(v: string | null | undefined): string {
  if (!v) return "";
  const s = v.slice(0, 10);
  const [y, m, d] = s.split("-");
  return d && m && y ? `${d}/${m}/${y}` : v;
}

export function dateTime(v: string | null | undefined): string {
  if (!v) return "";
  const d = new Date(v);
  if (Number.isNaN(d.getTime())) return v;
  return d.toLocaleString("vi-VN", { hour12: false });
}

/** Local calendar date as YYYY-MM-DD (not UTC). */
export function today(): string {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

export function addDays(isoDate: string, days: number): string {
  const [y, m, d] = isoDate.split("-").map(Number);
  const dt = new Date(y, m - 1, d + days);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${dt.getFullYear()}-${p(dt.getMonth() + 1)}-${p(dt.getDate())}`;
}

/** Parses a user-entered decimal ("1.234,5" or "1234.5" or "1,234.5"). Returns null when invalid. */
export function parseDecimal(input: string): number | null {
  const s = input.trim().replace(/\s/g, "");
  if (s === "") return null;
  let norm = s;
  if (s.includes(",") && s.includes(".")) {
    // whichever comes last is the decimal separator
    norm = s.lastIndexOf(",") > s.lastIndexOf(".") ? s.replace(/\./g, "").replace(",", ".") : s.replace(/,/g, "");
  } else if (s.includes(",")) {
    const parts = s.split(",");
    norm = parts.length === 2 && parts[1].length !== 3 ? s.replace(",", ".") : s.replace(/,/g, "");
  } else if ((s.match(/\./g) ?? []).length > 1) {
    norm = s.replace(/\./g, "");
  }
  if (!/^-?\d+(\.\d+)?$/.test(norm)) return null;
  return Number(norm);
}
