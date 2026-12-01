import { useEffect, useMemo, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import { DataTable, Field, Section } from "@/components/common";
import { LocationSelect, ProductPicker, SupplierSelect, WarehouseSelect, useWarehouses } from "@/components/pickers";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { useFetch } from "@/hooks/useList";
import { date, money, parseDecimal, qty, today } from "@/lib/format";
import type { Row } from "@/types";
import {
  call, dateCol, decOrThrow, DocHeader, DocumentList, noCol, NumCell, PrintHeading, RemoveLine, requestId, run, Signatures, statusCol, useLines,
} from "../documents/shared";

export function ReceiptsList() {
  return (
    <DocumentList
      title="Phiếu nhập kho"
      method="receipts.list"
      basePath="/receipts"
      newLabel="Tạo phiếu nhập"
      createPerm="receipts.create"
      fileName="phieu-nhap"
      statuses={["DRAFT", "POSTED", "CANCELLED"]}
      columns={[
        noCol("receipt_no", "Số phiếu"),
        dateCol("receipt_date"),
        { key: "supplier_name", header: "Nhà cung cấp", sort: "supplier_name" },
        { key: "warehouse_code", header: "Kho" },
        { key: "po_no", header: "Đơn mua", className: "font-mono text-xs" },
        { key: "line_count", header: "Số dòng", align: "right" },
        { key: "total_quantity", header: "Tổng SL", align: "right", render: (r) => qty(r.total_quantity) },
        { key: "total_amount", header: "Giá trị", align: "right", render: (r) => money(r.total_amount) },
        statusCol,
      ]}
    />
  );
}

export function ReceiptPage() {
  const { id } = useParams();
  const isNew = id === "new";
  const navigate = useNavigate();
  const warehouses = useWarehouses();
  const { data, reload } = useFetch<{ header: Row; items: Row[] }>("receipts.get", { id }, [id], !isNew);
  const [h, setH] = useState<Row>({ receipt_date: today(), warehouse_id: "", supplier_id: "", notes: "" });
  const lines = useLines();
  const [rid] = useState(requestId);

  useEffect(() => {
    if (isNew && !h.warehouse_id && warehouses[0]) setH((s) => ({ ...s, warehouse_id: warehouses[0].id }));
  }, [isNew, warehouses, h.warehouse_id]);
  useEffect(() => {
    if (data) {
      setH(data.header);
      lines.reset(data.items.map((i) => ({ ...i, quantity: String(i.quantity), unit_cost: String(i.unit_cost), expected_quantity: i.expected_quantity, lot_number: i.lot_number ?? "", expiry_date: i.expiry_date ?? "" })));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data]);

  const header = isNew ? null : data?.header ?? null;
  const editable = isNew || header?.status === "DRAFT";
  const total = useMemo(() => lines.lines.reduce((s, l) => s + (parseDecimal(String(l.quantity)) ?? 0) * (parseDecimal(String(l.unit_cost)) ?? 0), 0), [lines.lines]);

  const payload = () => ({
    id: isNew ? undefined : id,
    request_id: isNew ? rid : undefined,
    receipt_date: h.receipt_date,
    supplier_id: h.supplier_id || null,
    warehouse_id: h.warehouse_id,
    purchase_order_id: h.purchase_order_id || null,
    notes: h.notes,
    items: lines.lines.map((l, i) => {
      const label = `Dòng ${i + 1} (${l.sku})`;
      if (l.track_lots && !String(l.lot_number ?? "").trim()) throw new Error(`${label}: cần số lô`);
      if (l.track_expiry && !l.expiry_date) throw new Error(`${label}: cần hạn sử dụng`);
      return {
        product_id: l.product_id,
        location_id: l.location_id || null,
        purchase_order_item_id: l.purchase_order_item_id || null,
        expected_quantity: l.expected_quantity ?? null,
        quantity: decOrThrow(l.quantity, `${label} số lượng`, { positive: true }),
        unit_cost: decOrThrow(l.unit_cost, `${label} đơn giá`, { allowZero: true }),
        lot_number: l.lot_number || null,
        expiry_date: l.expiry_date || null,
        notes: l.notes || null,
      };
    }),
  });

  const save = async () => {
    const r = await run(() => call<{ id: string }>("receipts.save", payload()), "Đã lưu phiếu nhập");
    if (r) (isNew ? navigate(`/receipts/${r.id}`, { replace: true }) : reload());
  };
  const post = async () => {
    if (editable) {
      const saved = await run(() => call<{ id: string }>("receipts.save", payload()));
      if (!saved) return;
    }
    if (await run(() => call("receipts.post", { id }), "Đã ghi sổ phiếu nhập. Tồn kho đã được cập nhật.")) reload();
    else reload();
  };
  const cancel = async () => {
    if (await run(() => call("receipts.cancel", { id }), "Đã huỷ phiếu")) reload();
  };

  return (
    <div className="mx-auto max-w-[1500px]">
      <PrintHeading title="Phiếu nhập kho" no={header?.receipt_no} dateText={date(h.receipt_date)} />
      <DocHeader
        title={header ? `Phiếu nhập ${header.receipt_no}` : "Tạo phiếu nhập kho"}
        header={header}
        editable={editable}
        backTo="/receipts"
        onSave={save}
        onPost={post}
        onCancel={cancel}
        createPerm="receipts.create"
        postPerm="receipts.post"
        postLabel="Xác nhận nhập kho"
        postDescription="Số lượng sẽ được cộng vào tồn kho và ghi vào sổ kho. Không thể sửa phiếu sau khi ghi sổ."
      />
      <Section className="mb-4">
        <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
          <Field label="Ngày nhập" required><Input type="date" disabled={!editable} value={h.receipt_date ?? ""} onChange={(e) => setH({ ...h, receipt_date: e.target.value })} /></Field>
          <Field label="Kho nhập" required><WarehouseSelect disabled={!editable || !!h.purchase_order_id} value={h.warehouse_id ?? ""} onChange={(v) => setH({ ...h, warehouse_id: v })} placeholder="— Chọn kho —" /></Field>
          <Field label="Nhà cung cấp"><SupplierSelect disabled={!editable || !!h.purchase_order_id} value={h.supplier_id ?? ""} onChange={(v) => setH({ ...h, supplier_id: v })} placeholder="— Không —" /></Field>
          <Field label="Đơn mua hàng">
            <div className="flex h-9 items-center text-sm">
              {h.purchase_order_id ? <Link className="text-primary font-mono hover:underline" to={`/purchase-orders/${h.purchase_order_id}`}>{h.po_no ?? "Xem đơn"}</Link> : <span className="text-muted-foreground">—</span>}
            </div>
          </Field>
          <Field label="Ghi chú" className="col-span-2 md:col-span-4"><Textarea rows={1} disabled={!editable} value={h.notes ?? ""} onChange={(e) => setH({ ...h, notes: e.target.value })} /></Field>
        </div>
      </Section>
      <Section title={`Hàng nhập (${lines.lines.length} dòng) · Tổng giá trị ${money(total)} ₫`}>
        {editable && (
          <div className="no-print mb-3">
            <ProductPicker
              autoFocus={isNew}
              warehouseId={h.warehouse_id}
              onPick={(p) => {
                const existing = lines.lines.find((l) => l.product_id === p.id && !p.track_lots && !l.purchase_order_item_id);
                if (existing) lines.update(existing._key, { quantity: String((parseDecimal(String(existing.quantity)) ?? 0) + 1) });
                else lines.add({ product_id: p.id, sku: p.sku, product_name: p.name, uom: p.uom, quantity: "1", unit_cost: String(p.cost_price), location_id: p.default_location_id ?? "", track_lots: p.track_lots, track_expiry: p.track_expiry, lot_number: "", expiry_date: "" });
              }}
            />
          </div>
        )}
        <DataTable
          dense
          rowKey="_key"
          rows={lines.lines}
          empty="Quét mã vạch hoặc tìm sản phẩm để thêm dòng"
          columns={[
            { key: "_n", header: "#", render: (_, i) => i + 1 },
            { key: "sku", header: "SKU", className: "font-mono text-xs" },
            { key: "product_name", header: "Sản phẩm", className: "min-w-48" },
            { key: "uom", header: "ĐVT" },
            { key: "location_id", header: "Vị trí", render: (l) => editable
              ? <LocationSelect className="h-8 w-36" warehouseId={h.warehouse_id} value={l.location_id ?? ""} onChange={(v) => lines.update(l._key, { location_id: v })} />
              : l.location_code },
            { key: "expected_quantity", header: "SL đặt", align: "right", render: (l) => (l.expected_quantity != null ? qty(l.expected_quantity) : "") },
            { key: "quantity", header: "SL nhận", align: "right", render: (l) => editable ? <NumCell className="w-24" value={String(l.quantity)} onChange={(v) => lines.update(l._key, { quantity: v })} /> : qty(l.quantity) },
            { key: "unit_cost", header: "Đơn giá", align: "right", render: (l) => editable ? <NumCell className="w-28" value={String(l.unit_cost)} onChange={(v) => lines.update(l._key, { unit_cost: v })} /> : money(l.unit_cost) },
            { key: "lot_number", header: "Số lô", render: (l) => editable
              ? <Input className="h-8 w-28" value={l.lot_number ?? ""} placeholder={l.track_lots ? "bắt buộc" : "tự động"} onChange={(e) => lines.update(l._key, { lot_number: e.target.value })} />
              : <span className="font-mono text-xs">{l.lot_number}</span> },
            { key: "expiry_date", header: "HSD", render: (l) => editable
              ? <Input type="date" className="h-8 w-36" value={l.expiry_date ?? ""} onChange={(e) => lines.update(l._key, { expiry_date: e.target.value })} />
              : date(l.expiry_date) },
            { key: "_t", header: "Thành tiền", align: "right", render: (l) => money((parseDecimal(String(l.quantity)) ?? 0) * (parseDecimal(String(l.unit_cost)) ?? 0)) },
            ...(editable ? [{ key: "_x", header: "", render: (l: Row) => <RemoveLine onClick={() => lines.remove(l._key)} /> }] : []),
          ]}
        />
        {header?.supplier_name && <p className="print-only mt-3 text-xs">Nhà cung cấp: {header.supplier_name} · Kho: {header.warehouse_name}</p>}
        <Signatures roles={["Người lập phiếu", "Người giao hàng", "Thủ kho", "Kế toán"]} />
      </Section>
    </div>
  );
}
