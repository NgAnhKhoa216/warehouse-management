import { useEffect, useMemo, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import { ArrowLeft, Ban, CheckCircle2, PackageCheck, Save, Send, Undo2 } from "lucide-react";
import { ConfirmButton, DataTable, Field, PageHeader, Section, StatusBadge } from "@/components/common";
import { PrintButton, ProductPicker, SupplierSelect, WarehouseSelect, useWarehouses } from "@/components/pickers";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { useHotkey } from "@/hooks/useHotkey";
import { useFetch } from "@/hooks/useList";
import { date, dateTime, money, parseDecimal, qty, today } from "@/lib/format";
import { useAuth } from "@/stores/auth";
import type { Row } from "@/types";
import { call, dateCol, decOrThrow, DocumentList, noCol, NumCell, PrintHeading, RemoveLine, run, Signatures, statusCol, useLines } from "../documents/shared";

export function PurchaseOrdersList() {
  return (
    <DocumentList
      title="Đơn mua hàng"
      method="po.list"
      basePath="/purchase-orders"
      newLabel="Tạo đơn mua"
      createPerm="po.manage"
      fileName="don-mua-hang"
      statuses={["DRAFT", "PENDING", "APPROVED", "PARTIALLY_RECEIVED", "COMPLETED", "CANCELLED"]}
      columns={[
        noCol("po_no", "Số đơn"),
        dateCol("order_date", "Ngày đặt"),
        dateCol("expected_date", "Ngày giao dự kiến"),
        { key: "supplier_name", header: "Nhà cung cấp", sort: "supplier_name" },
        { key: "warehouse_code", header: "Kho nhận" },
        { key: "total_amount", header: "Tổng tiền", sort: "total_amount", align: "right", render: (r) => money(r.total_amount) },
        { key: "outstanding_quantity", header: "SL còn lại", align: "right", render: (r) => qty(r.outstanding_quantity) },
        statusCol,
      ]}
    />
  );
}

export function PurchaseOrderPage() {
  const { id } = useParams();
  const isNew = id === "new";
  const navigate = useNavigate();
  const can = useAuth((s) => s.can);
  const warehouses = useWarehouses();
  const { data, reload } = useFetch<{ header: Row; items: Row[]; receipts: Row[] }>("po.get", { id }, [id], !isNew);
  const [h, setH] = useState<Row>({ order_date: today(), expected_date: "", supplier_id: "", warehouse_id: "", notes: "" });
  const lines = useLines();
  useEffect(() => {
    if (isNew && !h.warehouse_id && warehouses[0]) setH((s) => ({ ...s, warehouse_id: warehouses[0].id }));
  }, [isNew, warehouses, h.warehouse_id]);
  useEffect(() => {
    if (data) {
      setH({ ...data.header, expected_date: data.header.expected_date ?? "" });
      lines.reset(data.items.map((i) => ({ ...i, quantity: String(i.quantity), unit_price: String(i.unit_price) })));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data]);
  const header = isNew ? null : data?.header ?? null;
  const status = header?.status ?? "DRAFT";
  const editable = (isNew || status === "DRAFT" || status === "PENDING") && can("po.manage");
  const total = useMemo(() => lines.lines.reduce((s, l) => s + (parseDecimal(String(l.quantity)) ?? 0) * (parseDecimal(String(l.unit_price)) ?? 0), 0), [lines.lines]);

  const payload = () => {
    if (!h.supplier_id) throw new Error("Chọn nhà cung cấp");
    return {
      id: isNew ? undefined : id, supplier_id: h.supplier_id, warehouse_id: h.warehouse_id, order_date: h.order_date,
      expected_date: h.expected_date || null, notes: h.notes,
      items: lines.lines.map((l, i) => ({
        product_id: l.product_id,
        quantity: decOrThrow(l.quantity, `Dòng ${i + 1} (${l.sku}) số lượng`, { positive: true }),
        unit_price: decOrThrow(l.unit_price, `Dòng ${i + 1} đơn giá`, { allowZero: true }),
        notes: l.notes || null,
      })),
    };
  };
  const save = async () => {
    const r = await run(() => call<{ id: string }>("po.save", payload()), "Đã lưu đơn mua");
    if (r) (isNew ? navigate(`/purchase-orders/${r.id}`, { replace: true }) : reload());
    return r;
  };
  const action = async (a: string, msg: string) => {
    if (editable && (a === "submit" || a === "approve") && !(await run(() => call("po.save", payload())))) return;
    await run(() => call(`po.${a}`, { id }), msg);
    reload();
  };
  const receive = async () => {
    const r = await run(() => call<{ id: string }>("po.create_receipt", { id, receipt_date: today() }), "Đã tạo phiếu nhập nháp từ đơn mua");
    if (r) navigate(`/receipts/${r.id}`);
  };
  useHotkey("ctrl+s", () => save(), editable);

  return (
    <div className="mx-auto max-w-[1400px]">
      <PrintHeading title="Đơn đặt hàng" no={header?.po_no} dateText={date(h.order_date)} />
      <PageHeader
        title={header ? `Đơn mua ${header.po_no}` : "Tạo đơn mua hàng"}
        subtitle={header ? (
          <span className="flex flex-wrap items-center gap-2"><StatusBadge status={status} /> Tạo bởi {header.created_by_name} · {dateTime(header.created_at)}
            {header.approved_at && <> · Duyệt bởi {header.approved_by_name} {dateTime(header.approved_at)}</>}</span>
        ) : "Đơn mới (nháp)"}
        actions={
          <>
            <Button variant="outline" size="sm" onClick={() => navigate("/purchase-orders")}><ArrowLeft /> Danh sách</Button>
            {header && <PrintButton />}
            {editable && <Button variant="outline" size="sm" onClick={save} title="Ctrl+S"><Save /> Lưu</Button>}
            {header && status === "DRAFT" && can("po.manage") && <Button variant="outline" size="sm" onClick={() => action("submit", "Đã gửi duyệt")}><Send /> Gửi duyệt</Button>}
            {header && status === "PENDING" && can("po.manage") && <Button variant="outline" size="sm" onClick={() => action("reopen", "Đã trả về nháp")}><Undo2 /> Trả về nháp</Button>}
            {header && ["DRAFT", "PENDING", "APPROVED"].includes(status) && can("po.approve") && (
              <ConfirmButton variant="outline" size="sm" destructive title="Huỷ đơn mua?" confirmLabel="Huỷ đơn" onConfirm={() => action("cancel", "Đã huỷ đơn")}><Ban /> Huỷ đơn</ConfirmButton>
            )}
            {header && ["DRAFT", "PENDING"].includes(status) && can("po.approve") && (
              <ConfirmButton size="sm" title="Duyệt đơn mua?" description="Sau khi duyệt, đơn không thể sửa và có thể tạo phiếu nhập kho." confirmLabel="Duyệt" onConfirm={() => action("approve", "Đã duyệt đơn")}><CheckCircle2 /> Duyệt</ConfirmButton>
            )}
            {header && status === "PARTIALLY_RECEIVED" && can("po.approve") && (
              <ConfirmButton variant="outline" size="sm" title="Đóng đơn mua?" description="Đơn sẽ chuyển sang Hoàn tất, phần còn lại sẽ không được nhận nữa." onConfirm={() => action("close", "Đã đóng đơn")}>Đóng đơn</ConfirmButton>
            )}
            {header && ["APPROVED", "PARTIALLY_RECEIVED"].includes(status) && can("receipts.create") && (
              <Button size="sm" onClick={receive}><PackageCheck /> Nhận hàng</Button>
            )}
          </>
        }
      />
      <Section className="mb-4">
        <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
          <Field label="Nhà cung cấp" required><SupplierSelect disabled={!editable} value={h.supplier_id ?? ""} onChange={(v) => setH({ ...h, supplier_id: v })} /></Field>
          <Field label="Kho nhận" required><WarehouseSelect disabled={!editable} value={h.warehouse_id ?? ""} onChange={(v) => setH({ ...h, warehouse_id: v })} placeholder="— Chọn —" /></Field>
          <Field label="Ngày đặt" required><Input type="date" disabled={!editable} value={h.order_date ?? ""} onChange={(e) => setH({ ...h, order_date: e.target.value })} /></Field>
          <Field label="Ngày giao dự kiến"><Input type="date" disabled={!editable} value={h.expected_date ?? ""} onChange={(e) => setH({ ...h, expected_date: e.target.value })} /></Field>
          <Field label="Ghi chú" className="col-span-2 md:col-span-4"><Textarea rows={1} disabled={!editable} value={h.notes ?? ""} onChange={(e) => setH({ ...h, notes: e.target.value })} /></Field>
        </div>
        {header && <div className="print-only mt-2 text-xs">Nhà cung cấp: {header.supplier_name} · {header.supplier_address} · {header.supplier_phone}</div>}
      </Section>
      <Section title={`Hàng đặt (${lines.lines.length} dòng) · Tổng tiền ${money(total)} ₫`}>
        {editable && (
          <div className="no-print mb-3">
            <ProductPicker autoFocus={isNew} onPick={(p) => lines.add({ product_id: p.id, sku: p.sku, product_name: p.name, uom: p.uom, quantity: "1", unit_price: String(p.cost_price), received_quantity: 0 })} />
          </div>
        )}
        <DataTable
          dense rowKey="_key" rows={lines.lines}
          columns={[
            { key: "_n", header: "#", render: (_, i) => i + 1 },
            { key: "sku", header: "SKU", className: "font-mono text-xs" },
            { key: "product_name", header: "Sản phẩm", className: "min-w-48" },
            { key: "uom", header: "ĐVT" },
            { key: "quantity", header: "SL đặt", align: "right", render: (l) => editable ? <NumCell className="w-24" value={String(l.quantity)} onChange={(v) => lines.update(l._key, { quantity: v })} /> : qty(l.quantity) },
            { key: "unit_price", header: "Đơn giá", align: "right", render: (l) => editable ? <NumCell className="w-28" value={String(l.unit_price)} onChange={(v) => lines.update(l._key, { unit_price: v })} /> : money(l.unit_price) },
            { key: "_t", header: "Thành tiền", align: "right", render: (l) => money((parseDecimal(String(l.quantity)) ?? 0) * (parseDecimal(String(l.unit_price)) ?? 0)) },
            ...(!editable ? [
              { key: "received_quantity", header: "Đã nhận", align: "right" as const, render: (l: Row) => qty(l.received_quantity) },
              { key: "outstanding_quantity", header: "Còn lại", align: "right" as const, render: (l: Row) => <b>{qty(l.outstanding_quantity)}</b> },
            ] : []),
            ...(editable ? [{ key: "_x", header: "", render: (l: Row) => <RemoveLine onClick={() => lines.remove(l._key)} /> }] : []),
          ]}
        />
        <Signatures roles={["Người lập", "Người duyệt", "Nhà cung cấp xác nhận"]} />
      </Section>
      {data && data.receipts.length > 0 && (
        <Section title="Phiếu nhập từ đơn này" className="no-print mt-4">
          <DataTable dense rows={data.receipts} columns={[
            { key: "receipt_no", header: "Số phiếu", render: (r) => <Link className="text-primary font-mono text-xs hover:underline" to={`/receipts/${r.id}`}>{r.receipt_no}</Link> },
            { key: "receipt_date", header: "Ngày", render: (r) => date(r.receipt_date) },
            { key: "status", header: "Trạng thái", render: (r) => <StatusBadge status={r.status} /> },
          ]} />
        </Section>
      )}
    </div>
  );
}
