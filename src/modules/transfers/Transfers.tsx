import { useEffect, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { DataTable, Field, Section } from "@/components/common";
import { LocationSelect, LotSelect, ProductPicker, WarehouseSelect, useWarehouses } from "@/components/pickers";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { useFetch } from "@/hooks/useList";
import { date, qty, today } from "@/lib/format";
import type { Row } from "@/types";
import {
  call, dateCol, decOrThrow, DocHeader, DocumentList, noCol, NumCell, PrintHeading, RemoveLine, requestId, run, Signatures, statusCol, useLines,
} from "../documents/shared";

export function TransfersList() {
  return (
    <DocumentList
      title="Chuyển kho"
      method="transfers.list"
      basePath="/transfers"
      newLabel="Tạo phiếu chuyển"
      createPerm="transfers.create"
      fileName="chuyen-kho"
      statuses={["DRAFT", "POSTED", "CANCELLED"]}
      columns={[
        noCol("transfer_no", "Số phiếu"),
        dateCol("transfer_date"),
        { key: "source_warehouse_code", header: "Từ kho" },
        { key: "destination_warehouse_code", header: "Đến kho" },
        { key: "line_count", header: "Số dòng", align: "right" },
        { key: "total_quantity", header: "Tổng SL", align: "right", render: (r) => qty(r.total_quantity) },
        { key: "notes", header: "Ghi chú" },
        statusCol,
      ]}
    />
  );
}

export function TransferPage() {
  const { id } = useParams();
  const isNew = id === "new";
  const navigate = useNavigate();
  const warehouses = useWarehouses();
  const { data, reload } = useFetch<{ header: Row; items: Row[] }>("transfers.get", { id }, [id], !isNew);
  const [h, setH] = useState<Row>({ transfer_date: today(), source_warehouse_id: "", destination_warehouse_id: "", notes: "" });
  const lines = useLines();
  const [rid] = useState(requestId);

  useEffect(() => {
    if (isNew && !h.source_warehouse_id && warehouses[0]) setH((s) => ({ ...s, source_warehouse_id: warehouses[0].id, destination_warehouse_id: (warehouses[1] ?? warehouses[0]).id }));
  }, [isNew, warehouses, h.source_warehouse_id]);
  useEffect(() => {
    if (data) {
      setH(data.header);
      lines.reset(data.items.map((i) => ({ ...i, quantity: String(i.quantity), source_location_id: i.source_location_id ?? "", lot_id: i.lot_id ?? "" })));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data]);

  const header = isNew ? null : data?.header ?? null;
  const editable = isNew || header?.status === "DRAFT";
  const sameWh = h.source_warehouse_id && h.source_warehouse_id === h.destination_warehouse_id;
  const payload = () => ({
    id: isNew ? undefined : id,
    request_id: isNew ? rid : undefined,
    transfer_date: h.transfer_date, source_warehouse_id: h.source_warehouse_id, destination_warehouse_id: h.destination_warehouse_id, notes: h.notes,
    items: lines.lines.map((l, i) => {
      if (sameWh && !l.source_location_id) throw new Error(`Dòng ${i + 1}: chọn vị trí nguồn khi chuyển trong cùng một kho`);
      return {
        product_id: l.product_id,
        source_location_id: l.source_location_id || null,
        destination_location_id: l.destination_location_id || null,
        lot_id: l.lot_id || null,
        quantity: decOrThrow(l.quantity, `Dòng ${i + 1} (${l.sku}) số lượng`, { positive: true }),
        notes: l.notes || null,
      };
    }),
  });
  const save = async () => {
    const r = await run(() => call<{ id: string }>("transfers.save", payload()), "Đã lưu phiếu chuyển");
    if (r) (isNew ? navigate(`/transfers/${r.id}`, { replace: true }) : reload());
  };
  const post = async () => {
    if (editable && !(await run(() => call("transfers.save", payload())))) return;
    await run(() => call("transfers.post", { id }), "Đã chuyển kho thành công");
    reload();
  };
  const cancel = async () => {
    if (await run(() => call("transfers.cancel", { id }), "Đã huỷ phiếu")) reload();
  };

  return (
    <div className="mx-auto max-w-[1500px]">
      <PrintHeading title="Phiếu chuyển kho" no={header?.transfer_no} dateText={date(h.transfer_date)} />
      <DocHeader
        title={header ? `Phiếu chuyển ${header.transfer_no}` : "Tạo phiếu chuyển kho"}
        header={header} editable={editable} backTo="/transfers" onSave={save} onPost={post} onCancel={cancel}
        createPerm="transfers.create" postPerm="transfers.post" postLabel="Xác nhận chuyển kho"
        postDescription="Hàng được trừ ở kho nguồn và cộng vào kho đích trong cùng một giao dịch, giữ nguyên lô và giá vốn."
      />
      <Section className="mb-4">
        <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
          <Field label="Ngày chuyển" required><Input type="date" disabled={!editable} value={h.transfer_date ?? ""} onChange={(e) => setH({ ...h, transfer_date: e.target.value })} /></Field>
          <Field label="Kho nguồn" required><WarehouseSelect disabled={!editable} value={h.source_warehouse_id ?? ""} onChange={(v) => setH({ ...h, source_warehouse_id: v })} placeholder="— Chọn —" /></Field>
          <Field label="Kho đích" required><WarehouseSelect disabled={!editable} value={h.destination_warehouse_id ?? ""} onChange={(v) => setH({ ...h, destination_warehouse_id: v })} placeholder="— Chọn —" /></Field>
          <Field label="Ghi chú"><Textarea rows={1} disabled={!editable} value={h.notes ?? ""} onChange={(e) => setH({ ...h, notes: e.target.value })} /></Field>
        </div>
        {sameWh && <p className="text-muted-foreground mt-2 text-xs">Chuyển vị trí trong cùng kho: chọn vị trí nguồn và vị trí đích cho từng dòng.</p>}
      </Section>
      <Section title={`Hàng chuyển (${lines.lines.length} dòng)`}>
        {editable && (
          <div className="no-print mb-3">
            <ProductPicker autoFocus={isNew} warehouseId={h.source_warehouse_id}
              onPick={(p) => lines.add({ product_id: p.id, sku: p.sku, product_name: p.name, uom: p.uom, on_hand: p.on_hand, quantity: "1", source_location_id: "", destination_location_id: "", lot_id: "" })} />
          </div>
        )}
        <DataTable
          dense rowKey="_key" rows={lines.lines} empty="Quét mã vạch hoặc tìm sản phẩm để thêm dòng"
          columns={[
            { key: "_n", header: "#", render: (_, i) => i + 1 },
            { key: "sku", header: "SKU", className: "font-mono text-xs" },
            { key: "product_name", header: "Sản phẩm", className: "min-w-48" },
            { key: "uom", header: "ĐVT" },
            { key: "source_location_id", header: "Từ vị trí", render: (l) => editable
              ? <LocationSelect className="h-8 w-36" warehouseId={h.source_warehouse_id} value={l.source_location_id ?? ""} onChange={(v) => lines.update(l._key, { source_location_id: v, lot_id: "" })} placeholder="— Tự động —" />
              : l.source_location_code ?? "Tự động" },
            { key: "lot_id", header: "Lô", render: (l) => editable
              ? <LotSelect className="h-8 w-56" productId={l.product_id} warehouseId={h.source_warehouse_id} locationId={l.source_location_id} value={l.lot_id ?? ""} onChange={(v) => lines.update(l._key, { lot_id: v })} />
              : l.lot_number ?? "FEFO/FIFO" },
            { key: "destination_location_id", header: "Đến vị trí", render: (l) => editable
              ? <LocationSelect className="h-8 w-36" warehouseId={h.destination_warehouse_id} value={l.destination_location_id ?? ""} onChange={(v) => lines.update(l._key, { destination_location_id: v })} />
              : l.destination_location_code },
            { key: "quantity", header: "Số lượng", align: "right", render: (l) => editable ? <NumCell className="w-24" value={String(l.quantity)} onChange={(v) => lines.update(l._key, { quantity: v })} /> : qty(l.quantity) },
            ...(editable ? [{ key: "_x", header: "", render: (l: Row) => <RemoveLine onClick={() => lines.remove(l._key)} /> }] : []),
          ]}
        />
        {header && <p className="print-only mt-3 text-xs">Từ kho: {header.source_warehouse_name} → Đến kho: {header.destination_warehouse_name}</p>}
        <Signatures roles={["Người lập phiếu", "Thủ kho xuất", "Người vận chuyển", "Thủ kho nhập"]} />
      </Section>
    </div>
  );
}
