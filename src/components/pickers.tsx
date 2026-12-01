import { useEffect, useRef, useState } from "react";
import { Download, Printer, ScanBarcode } from "lucide-react";
import { toast } from "sonner";
import { create } from "zustand";
import { NativeSelect } from "@/components/common";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { call, errorMessage } from "@/lib/api";
import { pickSavePath, SPREADSHEET } from "@/lib/files";
import { qty } from "@/lib/format";
import { cn } from "@/lib/utils";
import type { Column } from "@/components/common";
import type { ListParams, Page, Row } from "@/types";

// ------------------------------------------------------------ reference data cache
type RefState = {
  warehouses: Row[];
  categories: Row[];
  suppliers: Row[];
  locations: Record<string, Row[]>;
  load: (force?: boolean) => Promise<void>;
  loadLocations: (warehouseId: string, force?: boolean) => Promise<Row[]>;
  loaded: boolean;
};

export const useRefData = create<RefState>((set, get) => ({
  warehouses: [],
  categories: [],
  suppliers: [],
  locations: {},
  loaded: false,
  load: async (force) => {
    if (get().loaded && !force) return;
    const [warehouses, categories, suppliers] = await Promise.all([
      call<Row[]>("warehouses.list").catch(() => []),
      call<Row[]>("categories.list").catch(() => []),
      call<Page<Row>>("suppliers.list", { all: true }).then((p) => p.items).catch(() => []),
    ]);
    set({ warehouses, categories, suppliers, loaded: true, ...(force ? { locations: {} } : {}) });
  },
  loadLocations: async (warehouseId, force) => {
    const cached = get().locations[warehouseId];
    if (cached && !force) return cached;
    const rows = await call<Row[]>("locations.list", { warehouse_id: warehouseId });
    set((s) => ({ locations: { ...s.locations, [warehouseId]: rows } }));
    return rows;
  },
}));

export function useWarehouses(activeOnly = true) {
  const { warehouses, load } = useRefData();
  useEffect(() => {
    load();
  }, [load]);
  return activeOnly ? warehouses.filter((w) => w.status === "ACTIVE") : warehouses;
}

export function WarehouseSelect({ value, onChange, placeholder, disabled, className, activeOnly = true }: { value: string; onChange: (v: string) => void; placeholder?: string; disabled?: boolean; className?: string; activeOnly?: boolean }) {
  const list = useWarehouses(activeOnly);
  return (
    <NativeSelect
      className={className}
      value={value}
      disabled={disabled}
      onChange={(e) => onChange(e.target.value)}
      placeholder={placeholder}
      options={list.map((w) => ({ value: w.id, label: `${w.code} – ${w.name}` }))}
    />
  );
}

export function useLocations(warehouseId: string | undefined) {
  const loadLocations = useRefData((s) => s.loadLocations);
  const cached = useRefData((s) => (warehouseId ? s.locations[warehouseId] : undefined));
  useEffect(() => {
    if (warehouseId) loadLocations(warehouseId).catch(() => undefined);
  }, [warehouseId, loadLocations]);
  return cached ?? [];
}

export function LocationSelect({ warehouseId, value, onChange, placeholder, className, disabled }: { warehouseId?: string; value: string; onChange: (v: string) => void; placeholder?: string; className?: string; disabled?: boolean }) {
  const list = useLocations(warehouseId).filter((l) => l.status === "ACTIVE");
  return (
    <NativeSelect
      className={className}
      value={value}
      disabled={disabled || !warehouseId}
      onChange={(e) => onChange(e.target.value)}
      placeholder={placeholder ?? "— Mặc định —"}
      options={list.map((l) => ({ value: l.id, label: l.is_default ? `${l.code} (mặc định)` : l.code }))}
    />
  );
}

export function CategorySelect({ value, onChange, placeholder = "Tất cả danh mục", className }: { value: string; onChange: (v: string) => void; placeholder?: string; className?: string }) {
  const { categories, load } = useRefData();
  useEffect(() => {
    load();
  }, [load]);
  return <NativeSelect className={className} value={value} onChange={(e) => onChange(e.target.value)} placeholder={placeholder} options={categories.map((c) => ({ value: c.id, label: c.name }))} />;
}

export function SupplierSelect({ value, onChange, placeholder = "— Chọn nhà cung cấp —", className, disabled }: { value: string; onChange: (v: string) => void; placeholder?: string; className?: string; disabled?: boolean }) {
  const { suppliers, load } = useRefData();
  useEffect(() => {
    load();
  }, [load]);
  return (
    <NativeSelect
      className={className}
      value={value}
      disabled={disabled}
      onChange={(e) => onChange(e.target.value)}
      placeholder={placeholder}
      options={suppliers.filter((s) => s.status === "ACTIVE" || s.id === value).map((s) => ({ value: s.id, label: `${s.code} – ${s.name}` }))}
    />
  );
}

// ------------------------------------------------------------ product search / barcode
export type ProductHit = { id: string; sku: string; barcode: string | null; name: string; uom: string; cost_price: number; selling_price: number; track_lots: boolean; track_expiry: boolean; default_location_id: string | null; on_hand: number };

/**
 * Product search box. Typing searches by SKU / name / barcode; a barcode scanner (which types
 * the code and presses Enter) selects the exact match immediately.
 */
export function ProductPicker({ onPick, warehouseId, autoFocus, placeholder }: { onPick: (p: ProductHit) => void; warehouseId?: string; autoFocus?: boolean; placeholder?: string }) {
  const [term, setTerm] = useState("");
  const [hits, setHits] = useState<ProductHit[]>([]);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const seq = useRef(0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!term.trim()) {
      setHits([]);
      return;
    }
    const my = ++seq.current;
    const t = setTimeout(() => {
      call<ProductHit[]>("products.lookup", { term, warehouse_id: warehouseId || null })
        .then((r) => {
          if (my === seq.current) {
            setHits(r);
            setActive(0);
            setOpen(true);
          }
        })
        .catch(() => undefined);
    }, 150);
    return () => clearTimeout(t);
  }, [term, warehouseId]);

  const pick = (p: ProductHit) => {
    onPick(p);
    setTerm("");
    setHits([]);
    setOpen(false);
    inputRef.current?.focus();
  };

  const onKeyDown = async (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((a) => Math.min(a + 1, hits.length - 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((a) => Math.max(a - 1, 0));
    } else if (e.key === "Enter") {
      e.preventDefault();
      // scanners are faster than the debounce: look up synchronously
      const t = term.trim();
      if (!t) return;
      const exact = (h: ProductHit) => h.barcode === t || h.sku.toLowerCase() === t.toLowerCase();
      let list = hits;
      if (!list.some(exact)) list = await call<ProductHit[]>("products.lookup", { term: t, warehouse_id: warehouseId || null }).catch(() => []);
      const hit = list.find(exact) ?? list[active];
      if (hit) pick(hit);
      else toast.warning(`Không tìm thấy sản phẩm "${t}"`);
    } else if (e.key === "Escape") {
      setOpen(false);
    }
  };

  return (
    <div className="relative">
      <ScanBarcode className="text-muted-foreground absolute top-2.5 left-2.5 size-4" />
      <Input
        ref={inputRef}
        autoFocus={autoFocus}
        value={term}
        onChange={(e) => setTerm(e.target.value)}
        onKeyDown={onKeyDown}
        onBlur={() => setTimeout(() => setOpen(false), 150)}
        onFocus={() => hits.length && setOpen(true)}
        placeholder={placeholder ?? "Quét mã vạch hoặc nhập SKU / tên sản phẩm để thêm…"}
        className="pl-8"
        aria-label="Tìm sản phẩm"
      />
      {open && hits.length > 0 && (
        <div className="bg-popover absolute z-50 mt-1 max-h-72 w-full overflow-auto rounded-md border shadow-lg">
          {hits.map((h, i) => (
            <button
              type="button"
              key={h.id}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => pick(h)}
              className={cn("flex w-full items-center justify-between gap-3 px-3 py-2 text-left text-sm", i === active ? "bg-accent" : "hover:bg-accent/60")}
            >
              <span className="min-w-0">
                <span className="font-mono text-xs">{h.sku}</span> <span className="truncate">{h.name}</span>
                {h.barcode && <span className="text-muted-foreground ml-2 text-xs">{h.barcode}</span>}
              </span>
              <span className="text-muted-foreground tabular shrink-0 text-xs">
                Tồn: {qty(h.on_hand)} {h.uom}
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** Lots with stock for a product in a warehouse (for issues, transfers, adjustments). */
export function LotSelect({ productId, warehouseId, locationId, value, onChange, className }: { productId: string; warehouseId?: string; locationId?: string; value: string; onChange: (v: string) => void; className?: string }) {
  const [rows, setRows] = useState<Row[]>([]);
  useEffect(() => {
    if (!productId || !warehouseId) return;
    call<Page<Row>>("inventory.balances", { group: "lot", product_id: productId, warehouse_id: warehouseId, location_id: locationId || undefined, all: true })
      .then((p) => setRows(p.items))
      .catch(() => setRows([]));
  }, [productId, warehouseId, locationId]);
  const lots = new Map<string, Row>();
  rows.forEach((r) => {
    const prev = lots.get(r.lot_id);
    lots.set(r.lot_id, prev ? { ...prev, quantity: prev.quantity + r.quantity } : r);
  });
  return (
    <NativeSelect
      className={className}
      value={value}
      onChange={(e) => onChange(e.target.value)}
      placeholder="Tự động (FEFO/FIFO)"
      options={[...lots.values()].map((l) => ({ value: l.lot_id, label: `${l.lot_number}${l.expiry_date ? ` · HSD ${l.expiry_date}` : ""} · tồn ${qty(l.quantity)}` }))}
    />
  );
}

// ------------------------------------------------------------ export / print
export function ExportButton({ method, params, columns, fileName }: { method: string; params: ListParams | Record<string, unknown>; columns: Column[]; fileName: string }) {
  const [busy, setBusy] = useState(false);
  const run = async () => {
    const path = await pickSavePath(`${fileName}.xlsx`, SPREADSHEET);
    if (!path) return;
    setBusy(true);
    try {
      const cols = columns.filter((c) => c.exportable !== false && c.header).map((c) => ({ key: c.key, header: c.header }));
      const { page: _p, page_size: _s, ...rest } = params as ListParams;
      const r = await call<{ rows: number }>("export.run", { method, params: rest, columns: cols, path });
      toast.success(`Đã xuất ${r.rows.toLocaleString("vi-VN")} dòng ra ${path}`);
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Button variant="outline" size="sm" onClick={run} disabled={busy} title="Xuất Excel / CSV">
      <Download /> Xuất file
    </Button>
  );
}

export function PrintButton({ label = "In" }: { label?: string }) {
  return (
    <Button variant="outline" size="sm" onClick={() => window.print()} title="In (Ctrl+P)">
      <Printer /> {label}
    </Button>
  );
}
