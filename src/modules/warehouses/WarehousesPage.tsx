import { useEffect, useState } from "react";
import { Pencil, Plus } from "lucide-react";
import { toast } from "sonner";
import { DataTable, Field, NativeSelect, PageHeader, Section, StatusBadge } from "@/components/common";
import { useRefData } from "@/components/pickers";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { useHotkey } from "@/hooks/useHotkey";
import { call, errorMessage } from "@/lib/api";
import { money, parseDecimal, qty } from "@/lib/format";
import { cn } from "@/lib/utils";
import { useCan } from "@/stores/auth";
import type { Row } from "@/types";

export function WarehousesPage() {
  const canManage = useCan("warehouses.manage");
  const { warehouses, load, loadLocations } = useRefData();
  const [selected, setSelected] = useState<string>("");
  const [locations, setLocations] = useState<Row[]>([]);
  const [editWh, setEditWh] = useState<Row | null>(null);
  const [editLoc, setEditLoc] = useState<Row | null>(null);

  useEffect(() => {
    load(true);
  }, [load]);
  useEffect(() => {
    if (!selected && warehouses[0]) setSelected(warehouses[0].id);
  }, [warehouses, selected]);
  const refreshLocations = () => selected && loadLocations(selected, true).then(setLocations).catch((e) => toast.error(errorMessage(e)));
  useEffect(() => {
    refreshLocations();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selected]);
  useHotkey("alt+n", () => canManage && setEditWh({}));
  const wh = warehouses.find((w) => w.id === selected);

  return (
    <div>
      <PageHeader title="Kho & vị trí lưu trữ" subtitle="Kho, khu vực, kệ, tầng, ô" actions={canManage && <Button size="sm" onClick={() => setEditWh({})}><Plus /> Thêm kho</Button>} />
      <div className="grid gap-4 xl:grid-cols-[minmax(0,5fr)_minmax(0,7fr)]">
        <Section title="Danh sách kho">
          <DataTable
            dense
            rows={warehouses}
            onRowClick={(r) => setSelected(r.id)}
            columns={[
              { key: "code", header: "Mã", render: (r) => <span className={cn("font-mono text-xs", r.id === selected && "text-primary font-semibold")}>{r.code}</span> },
              { key: "name", header: "Tên kho" },
              { key: "manager", header: "Quản lý" },
              { key: "location_count", header: "Vị trí", align: "right" },
              { key: "total_quantity", header: "SL tồn", align: "right", render: (r) => qty(r.total_quantity) },
              { key: "total_value", header: "Giá trị", align: "right", render: (r) => money(r.total_value) },
              { key: "status", header: "", render: (r) => <StatusBadge status={r.status} /> },
              ...(canManage ? [{ key: "_e", header: "", render: (r: Row) => <Button variant="ghost" size="icon" className="size-7" onClick={(e) => { e.stopPropagation(); setEditWh(r); }}><Pencil className="size-3.5" /></Button> }] : []),
            ]}
          />
        </Section>
        <Section
          title={wh ? `Vị trí trong kho ${wh.code}${wh.address ? ` · ${wh.address}` : ""}` : "Vị trí"}
          actions={canManage && wh && <Button size="sm" variant="outline" onClick={() => setEditLoc({ warehouse_id: wh.id })}><Plus /> Thêm vị trí</Button>}
        >
          <DataTable
            dense
            rows={locations}
            columns={[
              { key: "code", header: "Mã vị trí", className: "font-mono text-xs", render: (r) => <>{r.code}{r.is_default && <span className="text-muted-foreground ml-1">(mặc định)</span>}</> },
              { key: "zone", header: "Khu" },
              { key: "rack", header: "Kệ" },
              { key: "shelf", header: "Tầng" },
              { key: "bin", header: "Ô" },
              { key: "capacity", header: "Sức chứa", align: "right", render: (r) => qty(r.capacity) },
              { key: "quantity", header: "Đang chứa", align: "right", render: (r) => qty(r.quantity) },
              { key: "status", header: "", render: (r) => <StatusBadge status={r.status} /> },
              ...(canManage ? [{ key: "_e", header: "", render: (r: Row) => <Button variant="ghost" size="icon" className="size-7" onClick={() => setEditLoc(r)}><Pencil className="size-3.5" /></Button> }] : []),
            ]}
          />
        </Section>
      </div>
      {editWh && <WarehouseDialog wh={editWh} onClose={async (saved) => { setEditWh(null); if (saved) await load(true); }} />}
      {editLoc && <LocationDialog loc={editLoc} onClose={(saved) => { setEditLoc(null); if (saved) refreshLocations(); }} />}
    </div>
  );
}

function WarehouseDialog({ wh, onClose }: { wh: Row; onClose: (saved: boolean) => void }) {
  const [v, setV] = useState<Row>({ status: "ACTIVE", ...wh });
  const set = (k: string) => (e: React.ChangeEvent<HTMLInputElement | HTMLSelectElement>) => setV({ ...v, [k]: e.target.value });
  const save = async () => {
    if (!v.code?.trim() || !v.name?.trim()) return toast.error("Nhập mã và tên kho");
    try {
      await call("warehouses.save", v);
      toast.success("Đã lưu kho");
      onClose(true);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  useHotkey("ctrl+s", save);
  return (
    <Dialog open onOpenChange={(o) => !o && onClose(false)}>
      <DialogContent>
        <DialogHeader><DialogTitle>{wh.id ? `Sửa kho ${wh.code}` : "Thêm kho"}</DialogTitle></DialogHeader>
        <div className="grid grid-cols-2 gap-3">
          <Field label="Mã kho" required><Input autoFocus value={v.code ?? ""} onChange={set("code")} /></Field>
          <Field label="Trạng thái"><NativeSelect value={v.status} onChange={set("status")} options={[{ value: "ACTIVE", label: "Hoạt động" }, { value: "INACTIVE", label: "Ngưng" }]} /></Field>
          <Field label="Tên kho" required className="col-span-2"><Input value={v.name ?? ""} onChange={set("name")} /></Field>
          <Field label="Địa chỉ" className="col-span-2"><Input value={v.address ?? ""} onChange={set("address")} /></Field>
          <Field label="Người quản lý"><Input value={v.manager ?? ""} onChange={set("manager")} /></Field>
          <Field label="Điện thoại"><Input value={v.phone ?? ""} onChange={set("phone")} /></Field>
        </div>
        {!wh.id && <p className="text-muted-foreground text-xs">Kho mới sẽ có sẵn vị trí mặc định "DEFAULT".</p>}
        <DialogFooter><Button variant="outline" onClick={() => onClose(false)}>Huỷ</Button><Button onClick={save}>Lưu</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function LocationDialog({ loc, onClose }: { loc: Row; onClose: (saved: boolean) => void }) {
  const [v, setV] = useState<Row>({ status: "ACTIVE", ...loc, capacity: loc.capacity != null ? String(loc.capacity) : "" });
  const set = (k: string) => (e: React.ChangeEvent<HTMLInputElement | HTMLSelectElement>) => setV({ ...v, [k]: e.target.value });
  const auto = () => setV((s) => ({ ...s, code: [s.zone, s.rack, s.shelf, s.bin].filter(Boolean).join("-") }));
  const save = async () => {
    const cap = v.capacity?.trim() ? parseDecimal(v.capacity) : null;
    if (v.capacity?.trim() && cap === null) return toast.error("Sức chứa không hợp lệ");
    try {
      await call("locations.save", { ...v, capacity: cap === null ? null : String(cap) });
      toast.success("Đã lưu vị trí");
      onClose(true);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  useHotkey("ctrl+s", save);
  return (
    <Dialog open onOpenChange={(o) => !o && onClose(false)}>
      <DialogContent>
        <DialogHeader><DialogTitle>{loc.id ? `Sửa vị trí ${loc.code}` : "Thêm vị trí"}</DialogTitle></DialogHeader>
        <div className="grid grid-cols-4 gap-3">
          <Field label="Khu"><Input value={v.zone ?? ""} onChange={set("zone")} onBlur={() => !v.code && auto()} /></Field>
          <Field label="Kệ"><Input value={v.rack ?? ""} onChange={set("rack")} /></Field>
          <Field label="Tầng"><Input value={v.shelf ?? ""} onChange={set("shelf")} /></Field>
          <Field label="Ô"><Input value={v.bin ?? ""} onChange={set("bin")} onBlur={() => !loc.id && auto()} /></Field>
          <Field label="Mã vị trí" required className="col-span-2" hint="Tự tạo từ Khu-Kệ-Tầng-Ô nếu để trống"><Input value={v.code ?? ""} onChange={set("code")} /></Field>
          <Field label="Sức chứa"><Input inputMode="decimal" value={v.capacity ?? ""} onChange={set("capacity")} /></Field>
          <Field label="Trạng thái"><NativeSelect value={v.status} onChange={set("status")} options={[{ value: "ACTIVE", label: "Hoạt động" }, { value: "INACTIVE", label: "Ngưng" }]} /></Field>
          <Field label="Tên / mô tả" className="col-span-4"><Input value={v.name ?? ""} onChange={set("name")} /></Field>
        </div>
        <DialogFooter><Button variant="outline" onClick={() => onClose(false)}>Huỷ</Button><Button onClick={save}>Lưu</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
