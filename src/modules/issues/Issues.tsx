import { useEffect, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { DataTable, Field, Section } from "@/components/common";
import { LocationSelect, LotSelect, ProductPicker, WarehouseSelect, useWarehouses } from "@/components/pickers";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { useFetch } from "@/hooks/useList";
import { date, money, parseDecimal, qty, today } from "@/lib/format";
import type { Row } from "@/types";
import {
  call, dateCol, decOrThrow, DocHeader, DocumentList, noCol, NumCell, PrintHeading, RemoveLine, requestId, run, Signatures, statusCol, useLines,
} from "../documents/shared";

export function IssuesList() {
  return (
    <DocumentList
      title="Phiếu xuất kho"
      method="issues.list"
      basePath="/issues"
      newLabel="Tạo phiếu xuất"
      createPerm="issues.create"
      fileName="phieu-xuat"
      statuses={["DRAFT", "POSTED", "CANCELLED"]}
      columns={[
        noCol("issue_no", "Số phiếu"),
        dateCol("issue_date"),
        { key: "recipient", header: "Người nhận", sort: "recipient" },
        { key: "department", header: "Bộ phận" },
        { key: "customer", header: "Khách hàng" },
        { key: "reference", header: "Tham chiếu" },
        { key: "reason", header: "Lý do" },
        { key: "warehouse_code", header: "Kho" },
        { key: "total_quantity", header: "Tổng SL", align: "right", render: (r) => qty(r.total_quantity) },
        { key: "total_cost", header: "Giá vốn", align: "right", render: (r) => money(r.total_cost) },
        statusCol,
      ]}
    />
  );
}

export function IssuePage() {
  const { id } = useParams();
  const isNew = id === "new";
  const navigate = useNavigate();
  const warehouses = useWarehouses();
  const { data, reload } = useFetch<{ header: Row; items: Row[]; picks: Row[] }>("issues.get", { id }, [id], !isNew);
  const [h, setH] = useState<Row>({ issue_date: today(), warehouse_id: "", reason: "Xuất bán", recipient: "", department: "", customer: "", reference: "", notes: "" });
  const lines = useLines();
  const [rid] = useState(requestId);

  useEffect(() => {
    if (isNew && !h.warehouse_id && warehouses[0]) setH((s) => ({ ...s, warehouse_id: warehouses[0].id }));
  }, [isNew, warehouses, h.warehouse_id]);
  useEffect(() => {
    if (data) {
      setH(data.header);
      lines.reset(data.items.map((i) => ({ ...i, quantity: String(i.quantity), location_id: i.location_id ?? "", lot_id: i.lot_id ?? "" })));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data]);

  const header = isNew ? null : data?.header ?? null;
  const editable = isNew || header?.status === "DRAFT";
  const payload = () => {
    if (!String(h.reason ?? "").trim()) throw new Error("Nhập lý do xuất kho");
    return {
      id: isNew ? undefined : id,
      request_id: isNew ? rid : undefined,
      issue_date: h.issue_date, warehouse_id: h.warehouse_id, recipient: h.recipient, department: h.department, customer: h.customer,
      reference: h.reference, reason: h.reason, notes: h.notes,
      items: lines.lines.map((l, i) => ({
        product_id: l.product_id,
        location_id: l.location_id || null,
        lot_id: l.lot_id || null,
        quantity: decOrThrow(l.quantity, `Dòng ${i + 1} (${l.sku}) số lượng`, { positive: true }),
        notes: l.notes || null,
      })),
    };
  };
  const save = async () => {
    const r = await run(() => call<{ id: string }>("issues.save", payload()), "Đã lưu phiếu xuất");
    if (r) (isNew ? navigate(`/issues/${r.id}`, { replace: true }) : reload());
  };
  const post = async () => {
    if (editable && !(await run(() => call("issues.save", payload())))) return;
    await run(() => call("issues.post", { id }), "Đã ghi sổ phiếu xuất. Tồn kho đã được trừ.");
    reload();
  };
  const cancel = async () => {
    if (await run(() => call("issues.cancel", { id }), "Đã huỷ phiếu")) reload();
  };

  return (
    <div className="mx-auto max-w-[1500px]">
      <PrintHeading title="Phiếu xuất kho" no={header?.issue_no} dateText={date(h.issue_date)} />
      <DocHeader
        title={header ? `Phiếu xuất ${header.issue_no}` : "Tạo phiếu xuất kho"}
        header={header} editable={editable} backTo="/issues" onSave={save} onPost={post} onCancel={cancel}
        createPerm="issues.create" postPerm="issues.post" postLabel="Xác nhận xuất kho"
        postDescription="Hệ thống kiểm tra tồn kho khả dụng, trừ tồn theo nguyên tắc hết hạn trước – nhập trước (FEFO/FIFO) và ghi sổ kho."
      />
      <Section className="mb-4">
        <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
          <Field label="Ngày xuất" required><Input type="date" disabled={!editable} value={h.issue_date ?? ""} onChange={(e) => setH({ ...h, issue_date: e.target.value })} /></Field>
          <Field label="Kho xuất" required><WarehouseSelect disabled={!editable} value={h.warehouse_id ?? ""} onChange={(v) => setH({ ...h, warehouse_id: v })} placeholder="— Chọn kho —" /></Field>
          <Field label="Lý do xuất" required><Input disabled={!editable} value={h.reason ?? ""} onChange={(e) => setH({ ...h, reason: e.target.value })} list="issue-reasons" /></Field>
          <Field label="Người nhận"><Input disabled={!editable} value={h.recipient ?? ""} onChange={(e) => setH({ ...h, recipient: e.target.value })} /></Field>
          <Field label="Bộ phận"><Input disabled={!editable} value={h.department ?? ""} onChange={(e) => setH({ ...h, department: e.target.value })} /></Field>
          <Field label="Khách hàng"><Input disabled={!editable} value={h.customer ?? ""} onChange={(e) => setH({ ...h, customer: e.target.value })} /></Field>
          <Field label="Dự án / tham chiếu"><Input disabled={!editable} value={h.reference ?? ""} onChange={(e) => setH({ ...h, reference: e.target.value })} /></Field>
          <Field label="Ghi chú"><Textarea rows={1} disabled={!editable} value={h.notes ?? ""} onChange={(e) => setH({ ...h, notes: e.target.value })} /></Field>
        </div>
        <datalist id="issue-reasons">
          {["Xuất bán", "Xuất sản xuất", "Xuất sử dụng nội bộ", "Xuất trả nhà cung cấp", "Xuất bảo hành", "Xuất mẫu"].map((r) => <option key={r} value={r} />)}
        </datalist>
      </Section>
      <Section title={`Hàng xuất (${lines.lines.length} dòng)`}>
        {editable && (
          <div className="no-print mb-3">
            <ProductPicker
              autoFocus={isNew}
              warehouseId={h.warehouse_id}
              onPick={(p) => {
                const existing = lines.lines.find((l) => l.product_id === p.id && !l.lot_id && !l.location_id);
                if (existing) lines.update(existing._key, { quantity: String((parseDecimal(String(existing.quantity)) ?? 0) + 1) });
                else lines.add({ product_id: p.id, sku: p.sku, product_name: p.name, uom: p.uom, on_hand: p.on_hand, quantity: "1", location_id: "", lot_id: "", track_lots: p.track_lots });
              }}
            />
          </div>
        )}
        <DataTable
          dense rowKey="_key" rows={lines.lines} empty="Quét mã vạch hoặc tìm sản phẩm để thêm dòng"
          columns={[
            { key: "_n", header: "#", render: (_, i) => i + 1 },
            { key: "sku", header: "SKU", className: "font-mono text-xs" },
            { key: "product_name", header: "Sản phẩm", className: "min-w-48" },
            { key: "uom", header: "ĐVT" },
            ...(editable ? [{ key: "on_hand", header: "Tồn kho", align: "right" as const, render: (l: Row) => (l.on_hand != null ? qty(l.on_hand) : "") }] : []),
            { key: "location_id", header: "Vị trí", render: (l) => editable
              ? <LocationSelect className="h-8 w-36" warehouseId={h.warehouse_id} value={l.location_id ?? ""} onChange={(v) => lines.update(l._key, { location_id: v, lot_id: "" })} placeholder="— Tự động —" />
              : l.location_code ?? "Tự động" },
            { key: "lot_id", header: "Lô", render: (l) => editable
              ? <LotSelect className="h-8 w-56" productId={l.product_id} warehouseId={h.warehouse_id} locationId={l.location_id} value={l.lot_id ?? ""} onChange={(v) => lines.update(l._key, { lot_id: v })} />
              : l.lot_number ?? "FEFO/FIFO" },
            { key: "quantity", header: "Số lượng", align: "right", render: (l) => editable
              ? <NumCell className="w-24" value={String(l.quantity)} invalid={l.on_hand != null && (parseDecimal(String(l.quantity)) ?? 0) > l.on_hand} onChange={(v) => lines.update(l._key, { quantity: v })} />
              : qty(l.quantity) },
            ...(!editable ? [{ key: "total_cost", header: "Giá vốn", align: "right" as const, render: (l: Row) => money(l.total_cost) }] : []),
            ...(editable ? [{ key: "_x", header: "", render: (l: Row) => <RemoveLine onClick={() => lines.remove(l._key)} /> }] : []),
          ]}
        />
        {data?.picks && data.picks.length > 0 && (
          <div className="mt-4">
            <h3 className="mb-2 text-sm font-semibold">Chi tiết lấy hàng theo lô / vị trí</h3>
            <DataTable dense rows={data.picks} rowKey="lot_number" columns={[
              { key: "sku", header: "SKU", className: "font-mono text-xs" },
              { key: "location_code", header: "Vị trí" },
              { key: "lot_number", header: "Lô", className: "font-mono text-xs" },
              { key: "expiry_date", header: "HSD", render: (r) => date(r.expiry_date) },
              { key: "quantity", header: "Số lượng", align: "right", render: (r) => qty(r.quantity) },
              { key: "unit_cost", header: "Đơn giá vốn", align: "right", render: (r) => money(r.unit_cost) },
            ]} />
          </div>
        )}
        <Signatures roles={["Người lập phiếu", "Người nhận hàng", "Thủ kho", "Kế toán"]} />
      </Section>
    </div>
  );
}
