import { useEffect, useMemo } from "react";
import { Link, useSearchParams } from "react-router-dom";
import { DataTable, NativeSelect, PageHeader, Pagination, SearchInput, StatusBadge, type Column } from "@/components/common";
import { CategorySelect, ExportButton, PrintButton, WarehouseSelect } from "@/components/pickers";
import { Input } from "@/components/ui/input";
import { useList } from "@/hooks/useList";
import { addDays, date, dateTime, money, qty, today } from "@/lib/format";
import { ADJ_REASONS, REF_ROUTE, TXN_TYPE } from "@/lib/labels";
import { cn } from "@/lib/utils";
import { useAuth } from "@/stores/auth";
import type { ListParams } from "@/types";
import { PrintHeading } from "../documents/shared";

type Filter = "date" | "warehouse" | "category" | "search" | "status" | "txn_type" | "days" | "group";

export type ReportDef = {
  id: string;
  label: string;
  method: string;
  params?: ListParams;
  filters: Filter[];
  columns: Column[];
  sort?: string;
  perm?: string;
};

const productLink: Column = { key: "sku", header: "SKU", sort: "sku", className: "font-mono text-xs", render: (r) => <Link className="text-primary hover:underline" to={`/products/${r.product_id}`}>{r.sku}</Link> };
const docLink = (route: string): Column => ({ key: "document_no", header: "Số chứng từ", sort: "document_no", className: "font-mono text-xs", render: (r) => <Link className="text-primary hover:underline" to={`${route}/${r.document_id}`}>{r.document_no}</Link> });
const n = (key: string, header: string, sort?: string, fmt: (v: unknown) => string = qty as (v: unknown) => string): Column => ({ key, header, sort, align: "right", render: (r) => fmt(r[key]) });

export const movementColumns: Column[] = [
  { key: "occurred_at", header: "Thời gian", sort: "seq", render: (r) => dateTime(r.occurred_at) },
  { key: "txn_date", header: "Ngày CT", sort: "txn_date", render: (r) => date(r.txn_date) },
  { key: "txn_type", header: "Loại", sort: "txn_type", render: (r) => TXN_TYPE[r.txn_type] ?? r.txn_type },
  { key: "reference_no", header: "Chứng từ", className: "font-mono text-xs", render: (r) => <Link className="text-primary hover:underline" to={`${REF_ROUTE[r.reference_type]}/${r.reference_id}`}>{r.reference_no}</Link> },
  productLink,
  { key: "name", header: "Sản phẩm" },
  { key: "warehouse_code", header: "Kho" },
  { key: "location_code", header: "Vị trí" },
  { key: "lot_number", header: "Lô", className: "font-mono text-xs" },
  { key: "quantity", header: "SL", sort: "quantity", align: "right", render: (r) => <span className={r.quantity < 0 ? "text-destructive" : "text-success"}>{r.quantity > 0 ? "+" : ""}{qty(r.quantity)}</span> },
  n("unit_cost", "Đơn giá", undefined, money as (v: unknown) => string),
  n("value", "Giá trị", undefined, money as (v: unknown) => string),
  { key: "reason", header: "Lý do" },
  { key: "username", header: "Người dùng" },
];

export const REPORTS: ReportDef[] = [
  {
    id: "balance", label: "Tồn kho theo sản phẩm", method: "inventory.balances", params: { group: "product" }, filters: ["search", "warehouse", "category", "group"],
    columns: [productLink, { key: "name", header: "Sản phẩm", sort: "name" }, { key: "category_name", header: "Danh mục", sort: "category_name" }, { key: "warehouse_code", header: "Kho" }, { key: "location_code", header: "Vị trí" },
      { key: "lot_number", header: "Lô", className: "font-mono text-xs" }, { key: "expiry_date", header: "HSD", render: (r) => date(r.expiry_date) },
      { key: "uom", header: "ĐVT" }, n("quantity", "Tồn", "quantity"), n("reserved", "Giữ chỗ"), n("value", "Giá trị", "value", money as (v: unknown) => string)],
  },
  {
    id: "valuation", label: "Giá trị tồn kho", method: "reports.valuation", filters: ["search", "warehouse", "category"], sort: "value",
    columns: [productLink, { key: "name", header: "Sản phẩm", sort: "name" }, { key: "category_name", header: "Danh mục", sort: "category_name" }, { key: "uom", header: "ĐVT" },
      n("quantity", "Số lượng", "quantity"), n("average_cost", "Giá vốn BQ", undefined, money as (v: unknown) => string), n("value", "Giá trị tồn", "value", money as (v: unknown) => string),
      n("selling_price", "Giá bán", undefined, money as (v: unknown) => string), n("retail_value", "Giá trị theo giá bán", undefined, money as (v: unknown) => string)],
  },
  { id: "movements", label: "Biến động / thẻ kho", method: "reports.movements", filters: ["date", "search", "warehouse", "category", "txn_type"], columns: movementColumns },
  {
    id: "receipts", label: "Báo cáo nhập kho", method: "reports.documents", params: { kind: "receipts" }, filters: ["date", "search", "warehouse", "category", "status"],
    columns: [docLink("/receipts"), { key: "document_date", header: "Ngày", sort: "document_date", render: (r) => date(r.document_date) }, { key: "status", header: "TT", render: (r) => <StatusBadge status={r.status} /> },
      { key: "supplier_name", header: "Nhà cung cấp" }, { key: "po_no", header: "Đơn mua", className: "font-mono text-xs" }, { key: "warehouse_code", header: "Kho" }, { key: "sku", header: "SKU", sort: "sku", className: "font-mono text-xs" }, { key: "name", header: "Sản phẩm" },
      { key: "lot_number", header: "Lô" }, n("expected_quantity", "SL đặt"), n("quantity", "SL nhận", "quantity"), n("unit_cost", "Đơn giá", undefined, money as (v: unknown) => string), n("amount", "Thành tiền", "amount", money as (v: unknown) => string)],
  },
  {
    id: "issues", label: "Báo cáo xuất kho", method: "reports.documents", params: { kind: "issues" }, filters: ["date", "search", "warehouse", "category", "status"],
    columns: [docLink("/issues"), { key: "document_date", header: "Ngày", sort: "document_date", render: (r) => date(r.document_date) }, { key: "status", header: "TT", render: (r) => <StatusBadge status={r.status} /> },
      { key: "recipient", header: "Người nhận" }, { key: "department", header: "Bộ phận" }, { key: "customer", header: "Khách hàng" }, { key: "reason", header: "Lý do" }, { key: "warehouse_code", header: "Kho" },
      { key: "sku", header: "SKU", sort: "sku", className: "font-mono text-xs" }, { key: "name", header: "Sản phẩm" }, n("quantity", "Số lượng", "quantity"), n("amount", "Giá vốn", "amount", money as (v: unknown) => string)],
  },
  {
    id: "transfers", label: "Báo cáo chuyển kho", method: "reports.documents", params: { kind: "transfers" }, filters: ["date", "search", "warehouse", "category", "status"],
    columns: [docLink("/transfers"), { key: "document_date", header: "Ngày", sort: "document_date", render: (r) => date(r.document_date) }, { key: "status", header: "TT", render: (r) => <StatusBadge status={r.status} /> },
      { key: "source_warehouse_code", header: "Từ kho" }, { key: "source_location_code", header: "Từ vị trí" }, { key: "destination_warehouse_code", header: "Đến kho" }, { key: "destination_location_code", header: "Đến vị trí" },
      { key: "sku", header: "SKU", sort: "sku", className: "font-mono text-xs" }, { key: "name", header: "Sản phẩm" }, n("quantity", "Số lượng", "quantity")],
  },
  {
    id: "adjustments", label: "Báo cáo điều chỉnh", method: "reports.documents", params: { kind: "adjustments" }, filters: ["date", "search", "warehouse", "category", "status"],
    columns: [docLink("/adjustments"), { key: "document_date", header: "Ngày", sort: "document_date", render: (r) => date(r.document_date) }, { key: "status", header: "TT", render: (r) => <StatusBadge status={r.status} /> },
      { key: "reason_code", header: "Lý do", render: (r) => ADJ_REASONS[r.reason_code] ?? r.reason_code }, { key: "notes", header: "Diễn giải" }, { key: "warehouse_code", header: "Kho" }, { key: "location_code", header: "Vị trí" },
      { key: "sku", header: "SKU", sort: "sku", className: "font-mono text-xs" }, { key: "name", header: "Sản phẩm" }, n("quantity", "Chênh lệch", "quantity"), n("amount", "Giá trị", "amount", money as (v: unknown) => string)],
  },
  {
    id: "low", label: "Hàng sắp hết", method: "reports.alerts", params: { kind: "low" }, filters: ["search", "warehouse", "category"],
    columns: [productLink, { key: "name", header: "Sản phẩm", sort: "name" }, { key: "category_name", header: "Danh mục" }, { key: "uom", header: "ĐVT" }, n("on_hand", "Tồn", "on_hand"), n("min_stock", "Tối thiểu"), n("max_stock", "Tối đa"), n("suggested_order", "Đề xuất đặt"), { key: "last_issue_at", header: "Xuất gần nhất", render: (r) => dateTime(r.last_issue_at) }],
  },
  {
    id: "out", label: "Hàng hết", method: "reports.alerts", params: { kind: "out" }, filters: ["search", "warehouse", "category"],
    columns: [productLink, { key: "name", header: "Sản phẩm", sort: "name" }, { key: "category_name", header: "Danh mục" }, { key: "uom", header: "ĐVT" }, n("on_hand", "Tồn", "on_hand"), n("min_stock", "Tối thiểu"), n("suggested_order", "Đề xuất đặt"), { key: "last_issue_at", header: "Xuất gần nhất", render: (r) => dateTime(r.last_issue_at) }],
  },
  {
    id: "lots", label: "Lô & hạn sử dụng", method: "reports.lots", filters: ["search", "warehouse", "category", "days"],
    columns: [productLink, { key: "name", header: "Sản phẩm" }, { key: "lot_number", header: "Lô", sort: "lot_number", className: "font-mono text-xs" }, { key: "expiry_date", header: "HSD", sort: "expiry_date", render: (r) => date(r.expiry_date) },
      { key: "days_to_expiry", header: "Còn (ngày)", align: "right" }, { key: "expiry_status", header: "Tình trạng", render: (r) => <StatusBadge status={r.expiry_status} /> }, { key: "warehouse_code", header: "Kho" }, { key: "location_code", header: "Vị trí" },
      n("quantity", "Số lượng", "quantity"), n("value", "Giá trị", undefined, money as (v: unknown) => string), { key: "received_at", header: "Ngày nhập", render: (r) => dateTime(r.received_at) }],
  },
];

export function ReportView({ def, title }: { def: ReportDef; title?: string }) {
  const company = useAuth((s) => s.company);
  const list = useList(def.method, { ...def.params, sort: def.sort, dir: def.sort ? "desc" : undefined, ...(def.filters.includes("date") ? { date_from: addDays(today(), -30), date_to: today() } : {}) });
  const p = list.params;
  const group = (p.group as string) ?? def.params?.group;
  const columns = useMemo(() => {
    if (def.id !== "balance") return def.columns;
    const hide: Record<string, string[]> = { product: ["warehouse_code", "location_code", "lot_number", "expiry_date"], warehouse: ["location_code", "lot_number", "expiry_date"], location: ["lot_number", "expiry_date"], lot: [] };
    return def.columns.filter((c) => !(hide[group ?? "product"] ?? []).includes(c.key));
  }, [def, group]);
  return (
    <div>
      <PrintHeading title={title ?? def.label} dateText={p.date_from ? `${date(p.date_from as string)} – ${date(p.date_to as string)}` : date(today())} />
      <div className="no-print mb-3 flex flex-wrap items-center gap-2">
        {def.filters.includes("search") && <SearchInput value={p.search ?? ""} onChange={(v) => list.set({ search: v })} placeholder="Tìm SKU / tên sản phẩm…" />}
        {def.filters.includes("group") && (
          <NativeSelect className="w-44" value={group} onChange={(e) => list.set({ group: e.target.value })}
            options={[{ value: "product", label: "Theo sản phẩm" }, { value: "warehouse", label: "Theo kho" }, { value: "location", label: "Theo vị trí" }, { value: "lot", label: "Theo lô" }]} />
        )}
        {def.filters.includes("warehouse") && <WarehouseSelect className="w-48" value={p.warehouse_id ?? ""} onChange={(v) => list.set({ warehouse_id: v })} placeholder="Mọi kho" activeOnly={false} />}
        {def.filters.includes("category") && <CategorySelect className="w-44" value={p.category_id ?? ""} onChange={(v) => list.set({ category_id: v })} />}
        {def.filters.includes("txn_type") && (
          <NativeSelect className="w-40" value={p.txn_type ?? ""} onChange={(e) => list.set({ txn_type: e.target.value })} placeholder="Mọi loại"
            options={Object.entries(TXN_TYPE).map(([value, label]) => ({ value, label }))} />
        )}
        {def.filters.includes("status") && (
          <NativeSelect className="w-36" value={p.status ?? ""} onChange={(e) => list.set({ status: e.target.value })} placeholder="Mọi trạng thái"
            options={[{ value: "POSTED", label: "Đã ghi sổ" }, { value: "DRAFT", label: "Nháp" }, { value: "CANCELLED", label: "Đã huỷ" }]} />
        )}
        {def.filters.includes("days") && (
          <NativeSelect className="w-44" value={String(p.days ?? "")} onChange={(e) => list.set({ days: e.target.value ? Number(e.target.value) : undefined })} placeholder="Tất cả lô còn hàng"
            options={[{ value: "0", label: "Đã hết hạn" }, { value: "30", label: "Hết hạn trong 30 ngày" }, { value: "60", label: "Trong 60 ngày" }, { value: "90", label: "Trong 90 ngày" }]} />
        )}
        {def.filters.includes("date") && (
          <>
            <Input type="date" className="w-40" value={p.date_from ?? ""} onChange={(e) => list.set({ date_from: e.target.value })} aria-label="Từ ngày" />
            <span className="text-muted-foreground">→</span>
            <Input type="date" className="w-40" value={p.date_to ?? ""} onChange={(e) => list.set({ date_to: e.target.value })} aria-label="Đến ngày" />
          </>
        )}
        <div className="ml-auto flex gap-2">
          <ExportButton method={def.method} params={list.params} columns={columns} fileName={`${def.id}-${today()}`} />
          <PrintButton />
        </div>
      </div>
      <DataTable rowKey="_" columns={columns} rows={list.data.items} loading={list.loading} params={list.params} onSort={(sort, dir) => list.set({ sort, dir })} />
      <Pagination data={list.data} onPage={(page) => list.set({ page })} onPageSize={(page_size) => list.set({ page_size })} />
      <p className="print-only mt-2 text-xs">{company.name} · In lúc {dateTime(new Date().toISOString())}</p>
    </div>
  );
}

export function ReportsPage() {
  const [sp, setSp] = useSearchParams();
  const current = REPORTS.find((r) => r.id === sp.get("r")) ?? REPORTS[0];
  useEffect(() => {
    if (!sp.get("r")) setSp({ r: current.id }, { replace: true });
  }, [sp, setSp, current.id]);
  return (
    <div>
      <PageHeader title="Báo cáo" subtitle="Lọc, sắp xếp, xuất Excel/CSV và in" />
      <div className="grid gap-4 lg:grid-cols-[220px_minmax(0,1fr)]">
        <nav className="no-print bg-card h-fit rounded-lg border p-1.5">
          {REPORTS.map((r) => (
            <button key={r.id} onClick={() => setSp({ r: r.id })}
              className={cn("block w-full rounded-md px-3 py-2 text-left text-sm", r.id === current.id ? "bg-primary/10 text-primary font-medium" : "hover:bg-muted")}>
              {r.label}
            </button>
          ))}
        </nav>
        <div className="min-w-0">
          <h2 className="no-print mb-3 text-base font-semibold">{current.label}</h2>
          <ReportView key={current.id} def={current} />
        </div>
      </div>
    </div>
  );
}
