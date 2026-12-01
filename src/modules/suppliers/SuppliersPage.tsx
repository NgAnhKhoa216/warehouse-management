import { useState } from "react";
import { Link } from "react-router-dom";
import { Pencil, Plus, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { ConfirmButton, DataTable, Field, NativeSelect, PageHeader, Pagination, SearchInput, StatusBadge, type Column } from "@/components/common";
import { ExportButton, PrintButton, useRefData } from "@/components/pickers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Textarea } from "@/components/ui/textarea";
import { useHotkey } from "@/hooks/useHotkey";
import { useFetch, useList } from "@/hooks/useList";
import { call, errorMessage } from "@/lib/api";
import { date, money } from "@/lib/format";
import { useCan } from "@/stores/auth";
import type { Row } from "@/types";

const columns: Column[] = [
  { key: "code", header: "Mã NCC", sort: "code", className: "font-mono text-xs" },
  { key: "name", header: "Tên nhà cung cấp", sort: "name" },
  { key: "contact_person", header: "Người liên hệ" },
  { key: "phone", header: "Điện thoại" },
  { key: "email", header: "Email" },
  { key: "tax_id", header: "MST" },
  { key: "payment_terms", header: "Điều khoản TT" },
  { key: "status", header: "Trạng thái", render: (r) => <StatusBadge status={r.status} /> },
];

export function SuppliersPage() {
  const canManage = useCan("suppliers.manage");
  const list = useList("suppliers.list", { sort: "code" });
  const [editing, setEditing] = useState<Row | null>(null);
  const [viewing, setViewing] = useState<string | null>(null);
  const reloadRef = useRefData((s) => s.load);
  useHotkey("alt+n", () => canManage && setEditing({}));
  return (
    <div>
      <PageHeader
        title="Nhà cung cấp"
        subtitle={`${list.data.total} nhà cung cấp`}
        actions={
          <>
            <ExportButton method="suppliers.list" params={list.params} columns={columns} fileName="nha-cung-cap" />
            <PrintButton />
            {canManage && <Button size="sm" onClick={() => setEditing({})}><Plus /> Thêm NCC</Button>}
          </>
        }
      />
      <div className="no-print mb-3 flex flex-wrap gap-2">
        <SearchInput value={list.params.search ?? ""} onChange={(v) => list.set({ search: v })} placeholder="Tìm mã, tên, điện thoại, email…" />
        <NativeSelect className="w-40" value={list.params.status ?? ""} onChange={(e) => list.set({ status: e.target.value })} placeholder="Mọi trạng thái"
          options={[{ value: "ACTIVE", label: "Hoạt động" }, { value: "INACTIVE", label: "Ngưng" }]} />
      </div>
      <DataTable
        columns={[
          ...columns,
          ...(canManage ? [{ key: "_e", header: "", exportable: false, render: (r: Row) => <Button variant="ghost" size="icon" className="no-print size-7" onClick={(e) => { e.stopPropagation(); setEditing(r); }}><Pencil className="size-3.5" /></Button> }] : []),
        ]}
        rows={list.data.items}
        loading={list.loading}
        params={list.params}
        onSort={(sort, dir) => list.set({ sort, dir })}
        onRowClick={(r) => setViewing(r.id)}
      />
      <Pagination data={list.data} onPage={(page) => list.set({ page })} onPageSize={(page_size) => list.set({ page_size })} />
      {editing && <SupplierDialog s={editing} onClose={(saved) => { setEditing(null); if (saved) { list.reload(); reloadRef(true); } }} />}
      {viewing && <SupplierDetail id={viewing} onClose={() => setViewing(null)} onDeleted={() => { setViewing(null); list.reload(); reloadRef(true); }} />}
    </div>
  );
}

function SupplierDialog({ s, onClose }: { s: Row; onClose: (saved: boolean) => void }) {
  const [v, setV] = useState<Row>({ status: "ACTIVE", ...s });
  const set = (k: string) => (e: React.ChangeEvent<HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>) => setV({ ...v, [k]: e.target.value });
  const save = async () => {
    if (!v.code?.trim() || !v.name?.trim()) return toast.error("Nhập mã và tên nhà cung cấp");
    if (v.email && !/^\S+@\S+\.\S+$/.test(v.email)) return toast.error("Email không hợp lệ");
    try {
      await call("suppliers.save", v);
      toast.success("Đã lưu nhà cung cấp");
      onClose(true);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  useHotkey("ctrl+s", save);
  return (
    <Dialog open onOpenChange={(o) => !o && onClose(false)}>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader><DialogTitle>{s.id ? `Sửa NCC ${s.code}` : "Thêm nhà cung cấp"}</DialogTitle></DialogHeader>
        <div className="grid grid-cols-2 gap-3">
          <Field label="Mã NCC" required><Input autoFocus value={v.code ?? ""} onChange={set("code")} /></Field>
          <Field label="Trạng thái"><NativeSelect value={v.status} onChange={set("status")} options={[{ value: "ACTIVE", label: "Hoạt động" }, { value: "INACTIVE", label: "Ngưng" }]} /></Field>
          <Field label="Tên nhà cung cấp" required className="col-span-2"><Input value={v.name ?? ""} onChange={set("name")} /></Field>
          <Field label="Người liên hệ"><Input value={v.contact_person ?? ""} onChange={set("contact_person")} /></Field>
          <Field label="Điện thoại"><Input value={v.phone ?? ""} onChange={set("phone")} /></Field>
          <Field label="Email"><Input type="email" value={v.email ?? ""} onChange={set("email")} /></Field>
          <Field label="Mã số thuế"><Input value={v.tax_id ?? ""} onChange={set("tax_id")} /></Field>
          <Field label="Địa chỉ" className="col-span-2"><Input value={v.address ?? ""} onChange={set("address")} /></Field>
          <Field label="Điều khoản thanh toán" className="col-span-2"><Input value={v.payment_terms ?? ""} onChange={set("payment_terms")} placeholder="VD: 30 ngày" /></Field>
          <Field label="Ghi chú" className="col-span-2"><Textarea rows={2} value={v.notes ?? ""} onChange={set("notes")} /></Field>
        </div>
        <DialogFooter><Button variant="outline" onClick={() => onClose(false)}>Huỷ</Button><Button onClick={save}>Lưu</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function SupplierDetail({ id, onClose, onDeleted }: { id: string; onClose: () => void; onDeleted: () => void }) {
  const canManage = useCan("suppliers.manage");
  const { data } = useFetch<{ supplier: Row; purchase_orders: Row[]; receipts: Row[] }>("suppliers.get", { id }, [id]);
  const s = data?.supplier;
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-3xl">
        <DialogHeader><DialogTitle>{s ? `${s.code} – ${s.name}` : "…"}</DialogTitle></DialogHeader>
        {s && (
          <>
            <div className="grid grid-cols-2 gap-x-6 gap-y-1 text-sm md:grid-cols-3">
              <div><span className="text-muted-foreground">Liên hệ:</span> {s.contact_person}</div>
              <div><span className="text-muted-foreground">ĐT:</span> {s.phone}</div>
              <div><span className="text-muted-foreground">Email:</span> {s.email}</div>
              <div><span className="text-muted-foreground">MST:</span> {s.tax_id}</div>
              <div className="col-span-2"><span className="text-muted-foreground">Địa chỉ:</span> {s.address}</div>
              <div><span className="text-muted-foreground">Thanh toán:</span> {s.payment_terms}</div>
            </div>
            <Tabs defaultValue="po">
              <TabsList>
                <TabsTrigger value="po">Đơn mua ({data!.purchase_orders.length})</TabsTrigger>
                <TabsTrigger value="gr">Phiếu nhập ({data!.receipts.length})</TabsTrigger>
              </TabsList>
              <TabsContent value="po" className="max-h-72 overflow-auto">
                <DataTable dense rows={data!.purchase_orders} columns={[
                  { key: "po_no", header: "Số đơn", render: (r) => <Link className="text-primary font-mono text-xs hover:underline" to={`/purchase-orders/${r.id}`}>{r.po_no}</Link> },
                  { key: "order_date", header: "Ngày đặt", render: (r) => date(r.order_date) },
                  { key: "status", header: "Trạng thái", render: (r) => <StatusBadge status={r.status} /> },
                  { key: "total_amount", header: "Tổng tiền", align: "right", render: (r) => money(r.total_amount) },
                ]} />
              </TabsContent>
              <TabsContent value="gr" className="max-h-72 overflow-auto">
                <DataTable dense rows={data!.receipts} columns={[
                  { key: "receipt_no", header: "Số phiếu", render: (r) => <Link className="text-primary font-mono text-xs hover:underline" to={`/receipts/${r.id}`}>{r.receipt_no}</Link> },
                  { key: "receipt_date", header: "Ngày", render: (r) => date(r.receipt_date) },
                  { key: "status", header: "Trạng thái", render: (r) => <StatusBadge status={r.status} /> },
                  { key: "total_amount", header: "Giá trị", align: "right", render: (r) => money(r.total_amount) },
                ]} />
              </TabsContent>
            </Tabs>
            {canManage && (
              <DialogFooter>
                <ConfirmButton variant="outline" destructive title={`Xoá nhà cung cấp ${s.code}?`} description="Chỉ xoá được nhà cung cấp chưa có đơn mua / phiếu nhập." confirmLabel="Xoá"
                  onConfirm={async () => { try { await call("suppliers.delete", { id }); toast.success("Đã xoá"); onDeleted(); } catch (e) { toast.error(errorMessage(e)); } }}>
                  <Trash2 /> Xoá
                </ConfirmButton>
              </DialogFooter>
            )}
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}
