import { useEffect, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import { DataTable, Field, NativeSelect, Section } from "@/components/common";
import { LocationSelect, LotSelect, ProductPicker, WarehouseSelect, useWarehouses } from "@/components/pickers";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { useFetch } from "@/hooks/useList";
import { date, money, qty, today } from "@/lib/format";
import { ADJ_REASONS } from "@/lib/labels";
import type { Row } from "@/types";
import {
  call, dateCol, decOrThrow, DocHeader, DocumentList, noCol, NumCell, PrintHeading, RemoveLine, requestId, run, Signatures, statusCol, useLines,
} from "../documents/shared";

export function AdjustmentsList() {
  return (
    <DocumentList
      title="Điều chỉnh tồn kho"
      method="adjustments.list"
      basePath="/adjustments"
      newLabel="Tạo phiếu điều chỉnh"
      createPerm="adjustments.create"
      fileName="dieu-chinh"
      statuses={["DRAFT", "POSTED", "CANCELLED"]}
      columns={[
        noCol("adjustment_no", "Số phiếu"),
        dateCol("adjustment_date"),
        { key: "reason_code", header: "Lý do", sort: "reason_code", render: (r) => ADJ_REASONS[r.reason_code] ?? r.reason_code },
        { key: "warehouse_code", header: "Kho" },
        { key: "line_count", header: "Số dòng", align: "right" },
        { key: "net_change", header: "Chênh lệch", align: "right", render: (r) => qty(r.net_change) },
        { key: "notes", header: "Ghi chú", className: "max-w-80 truncate" },
        statusCol,
      ]}
    />
  );
}

export function AdjustmentPage() {
  const { id } = useParams();
  const isNew = id === "new";
  const navigate = useNavigate();
  const warehouses = useWarehouses();
  const { data, reload } = useFetch<{ header: Row; items: Row[] }>("adjustments.get", { id }, [id], !isNew);
  const [h, setH] = useState<Row>({ adjustment_date: today(), warehouse_id: "", reason_code: "DAMAGED", notes: "" });
  const lines = useLines();
  const [rid] = useState(requestId);

  useEffect(() => {
    if (isNew && !h.warehouse_id && warehouses[0]) setH((s) => ({ ...s, warehouse_id: warehouses[0].id }));
  }, [isNew, warehouses, h.warehouse_id]);
  useEffect(() => {
    if (data) {
      setH(data.header);
      lines.reset(data.items.map((i) => ({ ...i, quantity_change: String(i.quantity_change), unit_cost: i.unit_cost != null ? String(i.unit_cost) : "", lot_id: i.lot_id ?? "" })));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data]);

  const header = isNew ? null : data?.header ?? null;
  const editable = isNew || header?.status === "DRAFT";
  const payload = () => {
    if (!String(h.notes ?? "").trim()) throw new Error("Ghi rõ lý do điều chỉnh trong phần ghi chú");
    return {
      id: isNew ? undefined : id,
      request_id: isNew ? rid : undefined,
      adjustment_date: h.adjustment_date, warehouse_id: h.warehouse_id, reason_code: h.reason_code, notes: h.notes,
      items: lines.lines.map((l, i) => ({
        product_id: l.product_id,
        location_id: l.location_id || null,
        lot_id: l.lot_id || null,
        quantity_change: decOrThrow(l.quantity_change, `Dòng ${i + 1} (${l.sku}) chênh lệch`, { allowNegative: true }),
        unit_cost: String(l.unit_cost ?? "").trim() ? decOrThrow(l.unit_cost, `Dòng ${i + 1} đơn giá`, { allowZero: true }) : null,
        notes: l.notes || null,
      })),
    };
  };
  const save = async () => {
    const r = await run(() => call<{ id: string }>("adjustments.save", payload()), "Đã lưu phiếu điều chỉnh");
    if (r) (isNew ? navigate(`/adjustments/${r.id}`, { replace: true }) : reload());
  };
  const post = async () => {
    if (editable && !(await run(() => call("adjustments.save", payload())))) return;
    await run(() => call("adjustments.post", { id }), "Đã ghi sổ điều chỉnh");
    reload();
  };
  const cancel = async () => {
    if (await run(() => call("adjustments.cancel", { id }), "Đã huỷ phiếu")) reload();
  };
  const reasons = Object.entries(ADJ_REASONS).filter(([k]) => k !== "COUNT" || h.reason_code === "COUNT");

  return (
    <div className="mx-auto max-w-[1400px]">
      <PrintHeading title="Phiếu điều chỉnh tồn kho" no={header?.adjustment_no} dateText={date(h.adjustment_date)} />
      <DocHeader
        title={header ? `Phiếu điều chỉnh ${header.adjustment_no}` : "Tạo phiếu điều chỉnh"}
        header={header} editable={editable} backTo="/adjustments" onSave={save} onPost={post} onCancel={cancel}
        createPerm="adjustments.create" postPerm="adjustments.post" postLabel="Ghi sổ điều chỉnh"
      />
      <Section className="mb-4">
        <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
          <Field label="Ngày" required><Input type="date" disabled={!editable} value={h.adjustment_date ?? ""} onChange={(e) => setH({ ...h, adjustment_date: e.target.value })} /></Field>
          <Field label="Kho" required><WarehouseSelect disabled={!editable} value={h.warehouse_id ?? ""} onChange={(v) => setH({ ...h, warehouse_id: v })} placeholder="— Chọn —" /></Field>
          <Field label="Lý do" required><NativeSelect disabled={!editable} value={h.reason_code} onChange={(e) => setH({ ...h, reason_code: e.target.value })} options={reasons.map(([value, label]) => ({ value, label }))} /></Field>
          <Field label="Từ phiếu kiểm kê">
            <div className="flex h-9 items-center text-sm">{header?.inventory_count_id ? <Link className="text-primary hover:underline" to={`/counts/${header.inventory_count_id}`}>{header.count_no}</Link> : "—"}</div>
          </Field>
          <Field label="Diễn giải (bắt buộc)" required className="col-span-2 md:col-span-4"><Textarea rows={2} disabled={!editable} value={h.notes ?? ""} onChange={(e) => setH({ ...h, notes: e.target.value })} /></Field>
        </div>
      </Section>
      <Section title={`Dòng điều chỉnh (${lines.lines.length})`}>
        {editable && (
          <div className="no-print mb-3">
            <ProductPicker warehouseId={h.warehouse_id} onPick={(p) => lines.add({ product_id: p.id, sku: p.sku, product_name: p.name, uom: p.uom, quantity_change: "-1", unit_cost: "", location_id: "", lot_id: "" })} />
            <p className="text-muted-foreground mt-1 text-xs">Số âm để giảm tồn (hư hỏng, mất), số dương để tăng tồn (phát hiện thừa). Đơn giá chỉ dùng khi tăng tồn vào lô mới.</p>
          </div>
        )}
        <DataTable
          dense rowKey="_key" rows={lines.lines}
          columns={[
            { key: "_n", header: "#", render: (_, i) => i + 1 },
            { key: "sku", header: "SKU", className: "font-mono text-xs" },
            { key: "product_name", header: "Sản phẩm", className: "min-w-48" },
            { key: "location_id", header: "Vị trí", render: (l) => editable
              ? <LocationSelect className="h-8 w-36" warehouseId={h.warehouse_id} value={l.location_id ?? ""} onChange={(v) => lines.update(l._key, { location_id: v, lot_id: "" })} />
              : l.location_code },
            { key: "lot_id", header: "Lô", render: (l) => editable
              ? <LotSelect className="h-8 w-56" productId={l.product_id} warehouseId={h.warehouse_id} locationId={l.location_id} value={l.lot_id ?? ""} onChange={(v) => lines.update(l._key, { lot_id: v })} />
              : l.lot_number ?? "Tự động" },
            { key: "quantity_change", header: "Chênh lệch (+/−)", align: "right", render: (l) => editable
              ? <NumCell className="w-24" value={String(l.quantity_change)} onChange={(v) => lines.update(l._key, { quantity_change: v })} />
              : <span className={Number(l.quantity_change) < 0 ? "text-destructive" : "text-success"}>{qty(l.quantity_change)}</span> },
            { key: "unit_cost", header: "Đơn giá (khi tăng)", align: "right", render: (l) => editable
              ? <NumCell className="w-28" value={String(l.unit_cost ?? "")} onChange={(v) => lines.update(l._key, { unit_cost: v })} />
              : money(l.unit_cost) },
            ...(editable ? [{ key: "_x", header: "", render: (l: Row) => <RemoveLine onClick={() => lines.remove(l._key)} /> }] : []),
          ]}
        />
        <Signatures roles={["Người lập phiếu", "Thủ kho", "Kiểm soát tồn kho", "Phê duyệt"]} />
      </Section>
    </div>
  );
}
