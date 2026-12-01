import { useEffect, useMemo, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import { ArrowLeft, CheckCircle2, Plus, Save } from "lucide-react";
import { ConfirmButton, DataTable, Field, NativeSelect, PageHeader, Pagination, Section, StatusBadge } from "@/components/common";
import { CategorySelect, LocationSelect, PrintButton, ProductPicker, WarehouseSelect, useWarehouses } from "@/components/pickers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { useHotkey } from "@/hooks/useHotkey";
import { useFetch, useList } from "@/hooks/useList";
import { date, money, parseDecimal, qty, today } from "@/lib/format";
import { cn } from "@/lib/utils";
import { useCan } from "@/stores/auth";
import type { Row } from "@/types";
import { call, NumCell, PrintHeading, run } from "../documents/shared";

export function CountsList() {
  const navigate = useNavigate();
  const canManage = useCan("counts.manage");
  const list = useList("counts.list");
  const [open, setOpen] = useState(false);
  useHotkey("alt+n", () => canManage && setOpen(true));
  return (
    <div>
      <PageHeader title="Kiểm kê kho" subtitle="Đếm thực tế, so sánh với sổ sách và ghi nhận chênh lệch"
        actions={canManage && <Button size="sm" onClick={() => setOpen(true)}><Plus /> Tạo phiếu kiểm kê</Button>} />
      <div className="no-print mb-3 flex gap-2">
        <NativeSelect className="w-44" value={list.params.status ?? ""} onChange={(e) => list.set({ status: e.target.value })} placeholder="Mọi trạng thái"
          options={[{ value: "IN_PROGRESS", label: "Đang kiểm" }, { value: "POSTED", label: "Đã ghi sổ" }, { value: "CANCELLED", label: "Đã huỷ" }]} />
        <WarehouseSelect className="w-48" value={list.params.warehouse_id ?? ""} onChange={(v) => list.set({ warehouse_id: v })} placeholder="Mọi kho" activeOnly={false} />
      </div>
      <DataTable rows={list.data.items} loading={list.loading} params={list.params} onSort={(sort, dir) => list.set({ sort, dir })}
        onRowClick={(r) => navigate(`/counts/${r.id}`)}
        columns={[
          { key: "count_no", header: "Số phiếu", sort: "count_no", className: "font-mono text-xs font-medium" },
          { key: "count_date", header: "Ngày", sort: "count_date", render: (r) => date(r.count_date) },
          { key: "warehouse_code", header: "Kho" },
          { key: "location_code", header: "Vị trí", render: (r) => r.location_code ?? "Toàn kho" },
          { key: "progress", header: "Đã đếm", align: "right", render: (r) => `${r.counted_count}/${r.line_count}` },
          { key: "adjustment_no", header: "Phiếu điều chỉnh", className: "font-mono text-xs" },
          { key: "status", header: "Trạng thái", render: (r) => <StatusBadge status={r.status} /> },
        ]} />
      <Pagination data={list.data} onPage={(page) => list.set({ page })} />
      {open && <CreateCountDialog onClose={(id) => { setOpen(false); if (id) navigate(`/counts/${id}`); }} />}
    </div>
  );
}

function CreateCountDialog({ onClose }: { onClose: (id?: string) => void }) {
  const warehouses = useWarehouses();
  const [v, setV] = useState<Row>({ count_date: today(), warehouse_id: warehouses[0]?.id ?? "", location_id: "", category_id: "", notes: "" });
  const create = async () => {
    const r = await run(() => call<{ id: string }>("counts.create", { ...v, location_id: v.location_id || null, category_id: v.category_id || null }), "Đã tạo phiếu kiểm kê");
    if (r) onClose(r.id);
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader><DialogTitle>Tạo phiếu kiểm kê</DialogTitle></DialogHeader>
        <div className="grid grid-cols-2 gap-3">
          <Field label="Ngày kiểm kê"><Input type="date" value={v.count_date} onChange={(e) => setV({ ...v, count_date: e.target.value })} /></Field>
          <Field label="Kho"><WarehouseSelect value={v.warehouse_id} onChange={(w) => setV({ ...v, warehouse_id: w, location_id: "" })} placeholder="— Chọn —" /></Field>
          <Field label="Chỉ vị trí"><LocationSelect warehouseId={v.warehouse_id} value={v.location_id} onChange={(l) => setV({ ...v, location_id: l })} placeholder="Toàn kho" /></Field>
          <Field label="Chỉ danh mục"><CategorySelect value={v.category_id} onChange={(c) => setV({ ...v, category_id: c })} placeholder="Mọi danh mục" /></Field>
          <Field label="Ghi chú" className="col-span-2"><Input value={v.notes} onChange={(e) => setV({ ...v, notes: e.target.value })} /></Field>
        </div>
        <p className="text-muted-foreground text-xs">Hệ thống chụp lại số lượng sổ sách của mọi dòng tồn kho trong phạm vi. Khi ghi sổ, chênh lệch được tính theo tồn kho tại thời điểm ghi sổ.</p>
        <DialogFooter><Button variant="outline" onClick={() => onClose()}>Huỷ</Button><Button onClick={create} disabled={!v.warehouse_id}>Tạo phiếu</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function CountPage() {
  const { id } = useParams();
  const navigate = useNavigate();
  const canManage = useCan("counts.manage");
  const canPost = useCan("counts.post");
  const { data, reload } = useFetch<{ header: Row; items: Row[] }>("counts.get", { id }, [id]);
  const [entries, setEntries] = useState<Record<string, string>>({});
  const [added, setAdded] = useState<Row[]>([]);
  const [filter, setFilter] = useState("");
  useEffect(() => {
    if (data) {
      setEntries(Object.fromEntries(data.items.map((i) => [i.id, i.counted_quantity != null ? String(i.counted_quantity) : ""])));
      setAdded([]);
    }
  }, [data]);
  const h = data?.header;
  const editable = h?.status === "IN_PROGRESS" && canManage;
  const items = useMemo(() => {
    const f = filter.trim().toLowerCase();
    return (data?.items ?? []).filter((i) => !f || i.sku.toLowerCase().includes(f) || i.product_name.toLowerCase().includes(f) || (i.location_code ?? "").toLowerCase().includes(f));
  }, [data, filter]);

  const save = async (silent = false) => {
    const list: Row[] = [];
    for (const i of data?.items ?? []) {
      const v = entries[i.id] ?? "";
      const n = v.trim() === "" ? null : parseDecimal(v);
      if (v.trim() !== "" && (n === null || n < 0)) throw new Error(`${i.sku}: số lượng đếm không hợp lệ`);
      const prev = i.counted_quantity;
      if ((n ?? null) !== (prev ?? null)) list.push({ id: i.id, counted_quantity: n === null ? null : String(n) });
    }
    for (const a of added) {
      const n = parseDecimal(a.counted ?? "");
      if (n === null || n < 0) throw new Error(`${a.sku}: số lượng đếm không hợp lệ`);
      list.push({ product_id: a.product_id, location_id: a.location_id || null, counted_quantity: String(n), unit_cost: String(a.cost_price ?? 0) });
    }
    if (list.length) await call("counts.record", { id, entries: list });
    if (!silent) reload();
    return true;
  };
  useHotkey("ctrl+s", () => run(() => save(), "Đã lưu số liệu đếm"), !!editable);

  if (!h) return null;
  const counted = Object.values(entries).filter((v) => v.trim() !== "").length;
  const varianceValue = (data?.items ?? []).reduce((s, i) => s + (i.variance_value ?? 0), 0);

  return (
    <div className="mx-auto max-w-[1400px]">
      <PrintHeading title="Phiếu kiểm kê kho" no={h.count_no} dateText={date(h.count_date)} />
      <PageHeader
        title={`Kiểm kê ${h.count_no}`}
        subtitle={<span className="flex items-center gap-2"><StatusBadge status={h.status} /> Kho {h.warehouse_code}{h.location_code ? ` / ${h.location_code}` : ""} · đã đếm {counted}/{data!.items.length} dòng
          {h.adjustment_id && <> · <Link className="text-primary hover:underline" to={`/adjustments/${h.adjustment_id}`}>Phiếu điều chỉnh {h.adjustment_no}</Link></>}</span>}
        actions={
          <>
            <Button variant="outline" size="sm" onClick={() => navigate("/counts")}><ArrowLeft /> Danh sách</Button>
            <PrintButton label="In phiếu đếm" />
            {editable && (
              <ConfirmButton variant="outline" size="sm" destructive title="Huỷ phiếu kiểm kê?" confirmLabel="Huỷ phiếu" onConfirm={async () => { await run(() => call("counts.cancel", { id }), "Đã huỷ"); reload(); }}>Huỷ</ConfirmButton>
            )}
            {editable && <Button size="sm" variant="outline" onClick={() => run(() => save(), "Đã lưu số liệu đếm")} title="Ctrl+S"><Save /> Lưu số đếm</Button>}
            {editable && canPost && (
              <ConfirmButton size="sm" title="Ghi sổ kết quả kiểm kê?"
                description="Chênh lệch giữa số đếm và tồn kho hiện tại sẽ được ghi thành một phiếu điều chỉnh (lý do: Kiểm kê). Các dòng chưa đếm được bỏ qua."
                confirmLabel="Ghi sổ"
                onConfirm={async () => { if ((await run(() => save(true))) === undefined) return; await run(() => call("counts.post", { id }), "Đã ghi sổ kết quả kiểm kê"); reload(); }}>
                <CheckCircle2 /> Ghi sổ chênh lệch
              </ConfirmButton>
            )}
          </>
        }
      />
      <Section title={h.status === "POSTED" ? `Chênh lệch (theo số sổ sách lúc tạo phiếu): ${money(varianceValue)} ₫` : "Bảng đếm"}>
        <div className="no-print mb-3 flex flex-wrap gap-2">
          <Input className="w-72" placeholder="Lọc theo SKU, tên, vị trí…" value={filter} onChange={(e) => setFilter(e.target.value)} />
          {editable && (
            <div className="min-w-80 flex-1">
              <ProductPicker warehouseId={h.warehouse_id} placeholder="Thêm hàng phát hiện thêm (không có trong danh sách)…"
                onPick={(p) => setAdded((a) => [...a, { product_id: p.id, sku: p.sku, product_name: p.name, uom: p.uom, cost_price: p.cost_price, location_id: h.location_id ?? "", counted: "" }])} />
            </div>
          )}
        </div>
        <DataTable
          dense rows={items}
          columns={[
            { key: "location_code", header: "Vị trí" },
            { key: "sku", header: "SKU", className: "font-mono text-xs" },
            { key: "product_name", header: "Sản phẩm" },
            { key: "lot_number", header: "Lô", className: "font-mono text-xs", render: (r) => r.lot_number ?? <i className="text-muted-foreground">mới</i> },
            { key: "uom", header: "ĐVT" },
            { key: "system_quantity", header: "Sổ sách", align: "right", render: (r) => qty(r.system_quantity) },
            { key: "counted", header: "Thực đếm", align: "right", render: (r) => editable
              ? <NumCell className="w-24" value={entries[r.id] ?? ""} onChange={(v) => setEntries({ ...entries, [r.id]: v })} />
              : <span className="print-area">{r.counted_quantity != null ? qty(r.counted_quantity) : <span className="print-only">________</span>}</span> },
            { key: "variance", header: "Chênh lệch", align: "right", render: (r) => {
              const c = editable ? parseDecimal(entries[r.id] ?? "") : r.counted_quantity;
              if (c === null || c === undefined) return "";
              const d = c - r.system_quantity;
              return <span className={cn(d < 0 && "text-destructive", d > 0 && "text-success")}>{d > 0 ? "+" : ""}{qty(d)}</span>;
            } },
          ]}
        />
        {added.length > 0 && (
          <div className="mt-3">
            <h3 className="mb-2 text-sm font-semibold">Hàng phát hiện thêm (chưa lưu)</h3>
            <DataTable dense rows={added} rowKey="sku" columns={[
              { key: "sku", header: "SKU", className: "font-mono text-xs" },
              { key: "product_name", header: "Sản phẩm" },
              { key: "location_id", header: "Vị trí", render: (a, i) => <LocationSelect className="h-8 w-40" warehouseId={h.warehouse_id} value={a.location_id} onChange={(v) => setAdded(added.map((x, j) => (j === i ? { ...x, location_id: v } : x)))} /> },
              { key: "counted", header: "Thực đếm", align: "right", render: (a, i) => <NumCell autoFocus className="w-24" value={a.counted} onChange={(v) => setAdded(added.map((x, j) => (j === i ? { ...x, counted: v } : x)))} /> },
            ]} />
          </div>
        )}
      </Section>
    </div>
  );
}
