import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { FileDown, FileUp, FolderTree, Pencil, Plus, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { z } from "zod";
import { ConfirmButton, DataTable, Field, NativeSelect, PageHeader, Pagination, SearchInput, StatusBadge, type Column } from "@/components/common";
import { CategorySelect, ExportButton, LocationSelect, PrintButton, useRefData, WarehouseSelect } from "@/components/pickers";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { useHotkey } from "@/hooks/useHotkey";
import { useList } from "@/hooks/useList";
import { call, errorMessage } from "@/lib/api";
import { pickOpenPath, pickSavePath, SPREADSHEET } from "@/lib/files";
import { money, parseDecimal, qty } from "@/lib/format";
import { useCan } from "@/stores/auth";
import type { Row } from "@/types";

export const productColumns: Column[] = [
  { key: "sku", header: "SKU", sort: "sku", className: "font-mono text-xs" },
  { key: "barcode", header: "Mã vạch", className: "font-mono text-xs" },
  { key: "name", header: "Tên sản phẩm", sort: "name", className: "max-w-80 truncate" },
  { key: "category_name", header: "Danh mục", sort: "category_name" },
  { key: "uom", header: "ĐVT" },
  { key: "on_hand", header: "Tồn kho", sort: "on_hand", align: "right", render: (r) => qty(r.on_hand) },
  { key: "min_stock", header: "Tối thiểu", align: "right", render: (r) => qty(r.min_stock) },
  { key: "cost_price", header: "Giá vốn", sort: "cost_price", align: "right", render: (r) => money(r.cost_price) },
  { key: "selling_price", header: "Giá bán", sort: "selling_price", align: "right", render: (r) => money(r.selling_price) },
  { key: "stock_value", header: "Giá trị tồn", sort: "stock_value", align: "right", render: (r) => money(r.stock_value) },
  { key: "default_location_code", header: "Vị trí", render: (r) => (r.default_location_code ? `${r.default_warehouse_code}/${r.default_location_code}` : "") },
  { key: "stock_status", header: "Tình trạng", render: (r) => <StatusBadge status={r.stock_status} /> },
  { key: "status", header: "Trạng thái", render: (r) => <StatusBadge status={r.status} /> },
];

export function ProductsPage() {
  const navigate = useNavigate();
  const canManage = useCan("products.manage");
  const list = useList("products.list", { sort: "sku", dir: "asc" });
  const [editing, setEditing] = useState<Row | null>(null);
  const [importOpen, setImportOpen] = useState(false);
  const [catOpen, setCatOpen] = useState(false);
  useHotkey("alt+n", () => canManage && setEditing({}));

  return (
    <div>
      <PageHeader
        title="Sản phẩm"
        subtitle={`${list.data.total.toLocaleString("vi-VN")} sản phẩm`}
        actions={
          <>
            <ExportButton method="products.list" params={list.params} columns={productColumns} fileName="san-pham" />
            <PrintButton />
            {canManage && (
              <>
                <Button variant="outline" size="sm" onClick={() => setCatOpen(true)}><FolderTree /> Danh mục</Button>
                <Button variant="outline" size="sm" onClick={() => setImportOpen(true)}><FileUp /> Nhập từ file</Button>
                <Button size="sm" onClick={() => setEditing({})} title="Alt+N"><Plus /> Thêm sản phẩm</Button>
              </>
            )}
          </>
        }
      />
      <div className="no-print mb-3 flex flex-wrap gap-2">
        <SearchInput value={list.params.search ?? ""} onChange={(v) => list.set({ search: v })} placeholder="Tìm SKU, tên, mã vạch…  ( / )" />
        <CategorySelect className="w-48" value={list.params.category_id ?? ""} onChange={(v) => list.set({ category_id: v })} />
        <NativeSelect
          className="w-40"
          value={list.params.stock_status ?? ""}
          onChange={(e) => list.set({ stock_status: e.target.value })}
          placeholder="Mọi tình trạng tồn"
          options={[{ value: "OK", label: "Đủ hàng" }, { value: "LOW", label: "Sắp hết" }, { value: "OUT", label: "Hết hàng" }, { value: "OVER", label: "Vượt tối đa" }]}
        />
        <NativeSelect
          className="w-40"
          value={list.params.status ?? ""}
          onChange={(e) => list.set({ status: e.target.value })}
          placeholder="Mọi trạng thái"
          options={[{ value: "ACTIVE", label: "Hoạt động" }, { value: "INACTIVE", label: "Ngưng" }, { value: "DISCONTINUED", label: "Ngừng kinh doanh" }]}
        />
        <WarehouseSelect className="w-48" value={(list.params.warehouse_id as string) ?? ""} onChange={(v) => list.set({ warehouse_id: v })} placeholder="Tồn: mọi kho" activeOnly={false} />
      </div>
      <DataTable
        columns={[
          ...productColumns,
          ...(canManage
            ? [{ key: "_edit", header: "", exportable: false, render: (r: Row) => (
                <Button variant="ghost" size="icon" className="no-print size-7" onClick={(e) => { e.stopPropagation(); setEditing(r); }} aria-label="Sửa"><Pencil className="size-3.5" /></Button>
              ) } as Column]
            : []),
        ]}
        rows={list.data.items}
        loading={list.loading}
        params={list.params}
        onSort={(sort, dir) => list.set({ sort, dir })}
        onRowClick={(r) => navigate(`/products/${r.id}`)}
      />
      <Pagination data={list.data} onPage={(page) => list.set({ page })} onPageSize={(page_size) => list.set({ page_size })} />
      {editing && <ProductDialog product={editing} onClose={(saved) => { setEditing(null); if (saved) list.reload(); }} />}
      <ImportDialog open={importOpen} onClose={() => { setImportOpen(false); list.reload(); }} />
      <CategoriesDialog open={catOpen} onClose={() => setCatOpen(false)} />
    </div>
  );
}

const dec = (msg: string, opts: { min?: number; optional?: boolean } = {}) =>
  z.string().refine((v) => (opts.optional && v.trim() === "") || (parseDecimal(v) !== null && parseDecimal(v)! >= (opts.min ?? 0)), msg);

const productSchema = z
  .object({
    sku: z.string().trim().min(1, "Nhập SKU").max(50).regex(/^[A-Za-z0-9\-_./]+$/, "Chỉ gồm chữ, số và - _ . /"),
    barcode: z.string().trim().max(64).regex(/^\S*$/, "Không chứa khoảng trắng"),
    name: z.string().trim().min(1, "Nhập tên sản phẩm").max(200),
    description: z.string(),
    category_id: z.string(),
    uom: z.string().trim().min(1, "Nhập đơn vị tính"),
    cost_price: dec("Giá không hợp lệ"),
    selling_price: dec("Giá không hợp lệ"),
    min_stock: dec("Số lượng không hợp lệ"),
    max_stock: dec("Số lượng không hợp lệ", { optional: true }),
    default_warehouse_id: z.string(),
    default_location_id: z.string(),
    track_lots: z.boolean(),
    track_expiry: z.boolean(),
    status: z.string(),
  })
  .refine((v) => v.max_stock.trim() === "" || parseDecimal(v.max_stock)! >= parseDecimal(v.min_stock)!, { path: ["max_stock"], message: "Phải ≥ tồn tối thiểu" });

type ProductForm = z.infer<typeof productSchema>;

function ProductDialog({ product, onClose }: { product: Row; onClose: (saved: boolean) => void }) {
  const isNew = !product.id;
  const warehouses = useRefData((s) => s.warehouses);
  const f = useForm<ProductForm>({
    resolver: zodResolver(productSchema),
    defaultValues: {
      sku: product.sku ?? "",
      barcode: product.barcode ?? "",
      name: product.name ?? "",
      description: product.description ?? "",
      category_id: product.category_id ?? "",
      uom: product.uom ?? "PCS",
      cost_price: String(product.cost_price ?? 0),
      selling_price: String(product.selling_price ?? 0),
      min_stock: String(product.min_stock ?? 0),
      max_stock: product.max_stock != null ? String(product.max_stock) : "",
      default_warehouse_id: warehouses.find((w) => w.code === product.default_warehouse_code)?.id ?? "",
      default_location_id: product.default_location_id ?? "",
      track_lots: product.track_lots ?? false,
      track_expiry: product.track_expiry ?? false,
      status: product.status ?? "ACTIVE",
    },
  });
  const e = f.formState.errors;
  const wh = f.watch("default_warehouse_id");
  const save = f.handleSubmit(async (v) => {
    try {
      await call("products.save", {
        id: product.id,
        sku: v.sku,
        barcode: v.barcode || null,
        name: v.name,
        description: v.description || null,
        category_id: v.category_id || null,
        uom: v.uom,
        cost_price: String(parseDecimal(v.cost_price)),
        selling_price: String(parseDecimal(v.selling_price)),
        min_stock: String(parseDecimal(v.min_stock)),
        max_stock: v.max_stock.trim() ? String(parseDecimal(v.max_stock)) : null,
        default_location_id: v.default_location_id || null,
        track_lots: v.track_lots,
        track_expiry: v.track_expiry,
        status: v.status,
      });
      toast.success(isNew ? "Đã thêm sản phẩm" : "Đã lưu sản phẩm");
      onClose(true);
    } catch (err) {
      toast.error(errorMessage(err));
    }
  });
  useHotkey("ctrl+s", () => save());
  return (
    <Dialog open onOpenChange={(o) => !o && onClose(false)}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader><DialogTitle>{isNew ? "Thêm sản phẩm" : `Sửa sản phẩm ${product.sku}`}</DialogTitle></DialogHeader>
        <form onSubmit={save} className="grid grid-cols-2 gap-3 md:grid-cols-4">
          <Field label="SKU" required error={e.sku?.message}><Input autoFocus {...f.register("sku")} /></Field>
          <Field label="Mã vạch" error={e.barcode?.message}><Input {...f.register("barcode")} /></Field>
          <Field label="Tên sản phẩm" required error={e.name?.message} className="col-span-2"><Input {...f.register("name")} /></Field>
          <Field label="Danh mục"><CategorySelect value={f.watch("category_id")} onChange={(v) => f.setValue("category_id", v)} placeholder="— Không —" /></Field>
          <Field label="Đơn vị tính" required error={e.uom?.message}><Input {...f.register("uom")} /></Field>
          <Field label="Giá vốn" error={e.cost_price?.message}><Input inputMode="decimal" {...f.register("cost_price")} /></Field>
          <Field label="Giá bán" error={e.selling_price?.message}><Input inputMode="decimal" {...f.register("selling_price")} /></Field>
          <Field label="Tồn tối thiểu" error={e.min_stock?.message}><Input inputMode="decimal" {...f.register("min_stock")} /></Field>
          <Field label="Tồn tối đa" error={e.max_stock?.message}><Input inputMode="decimal" {...f.register("max_stock")} /></Field>
          <Field label="Kho mặc định"><WarehouseSelect value={wh} onChange={(v) => { f.setValue("default_warehouse_id", v); f.setValue("default_location_id", ""); }} placeholder="— Không —" /></Field>
          <Field label="Vị trí mặc định"><LocationSelect warehouseId={wh} value={f.watch("default_location_id")} onChange={(v) => f.setValue("default_location_id", v)} placeholder="— Không —" /></Field>
          <Field label="Trạng thái">
            <NativeSelect {...f.register("status")} options={[{ value: "ACTIVE", label: "Hoạt động" }, { value: "INACTIVE", label: "Ngưng" }, { value: "DISCONTINUED", label: "Ngừng kinh doanh" }]} />
          </Field>
          <div className="col-span-2 flex items-end gap-5 pb-2 md:col-span-3">
            <label className="flex items-center gap-2 text-sm"><Checkbox checked={f.watch("track_lots")} onCheckedChange={(c) => f.setValue("track_lots", !!c)} /> Quản lý theo lô</label>
            <label className="flex items-center gap-2 text-sm"><Checkbox checked={f.watch("track_expiry")} onCheckedChange={(c) => f.setValue("track_expiry", !!c)} /> Bắt buộc hạn sử dụng</label>
          </div>
          <Field label="Mô tả" className="col-span-2 md:col-span-4"><Textarea rows={2} {...f.register("description")} /></Field>
          <DialogFooter className="col-span-2 md:col-span-4">
            <Button type="button" variant="outline" onClick={() => onClose(false)}>Huỷ</Button>
            <Button type="submit" disabled={f.formState.isSubmitting} title="Ctrl+S">Lưu</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function ImportDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [path, setPath] = useState<string | null>(null);
  const [result, setResult] = useState<Row | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!open) {
      setPath(null);
      setResult(null);
    }
  }, [open]);
  const run = async (dry: boolean) => {
    if (!path) return;
    setBusy(true);
    try {
      const r = await call<Row>("products.import", { path, dry_run: dry });
      setResult(r);
      if (!dry && r.errors.length === 0) toast.success(`Đã nhập: ${r.created} mới, ${r.updated} cập nhật`);
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  const template = async () => {
    const p = await pickSavePath("mau-nhap-san-pham.xlsx", SPREADSHEET);
    if (!p) return;
    try {
      await call("products.template", { path: p });
      toast.success("Đã lưu file mẫu");
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader><DialogTitle>Nhập sản phẩm từ Excel / CSV</DialogTitle></DialogHeader>
        <div className="grid gap-3 text-sm">
          <p className="text-muted-foreground">
            Dòng đầu là tiêu đề cột: <code className="text-xs">sku, barcode, name, description, category_code, uom, cost_price, selling_price, min_stock, max_stock, track_lots, track_expiry, status</code>.
            Sản phẩm có SKU đã tồn tại sẽ được cập nhật. Nếu có dòng lỗi, không dòng nào được lưu.
          </p>
          <div className="flex gap-2">
            <Button variant="outline" size="sm" onClick={template}><FileDown /> Tải file mẫu</Button>
            <Button variant="outline" size="sm" onClick={async () => { setResult(null); setPath(await pickOpenPath([{ name: "Excel/CSV", extensions: ["xlsx", "xls", "csv"] }])); }}>
              <FileUp /> Chọn file…
            </Button>
          </div>
          {path && <div className="bg-muted rounded px-2 py-1 font-mono text-xs break-all">{path}</div>}
          {result && (
            <div className="rounded-md border p-3">
              <div>
                {result.total_rows} dòng · <b>{result.created}</b> mới · <b>{result.updated}</b> cập nhật {result.dry_run && <span className="text-muted-foreground">(kiểm tra thử, chưa lưu)</span>}
              </div>
              {result.errors.length > 0 && (
                <ul className="text-destructive mt-2 max-h-40 list-disc overflow-auto pl-5 text-xs">
                  {result.errors.map((e: Row) => <li key={e.row}>Dòng {e.row}: {e.message}</li>)}
                </ul>
              )}
            </div>
          )}
        </div>
        <DialogFooter>
          <Button variant="outline" disabled={!path || busy} onClick={() => run(true)}>Kiểm tra thử</Button>
          <Button disabled={!path || busy} onClick={() => run(false)}>Nhập dữ liệu</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function CategoriesDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { categories, load } = useRefData();
  const [form, setForm] = useState<Row>({ code: "", name: "" });
  const save = async () => {
    try {
      await call("categories.save", { id: form.id, code: form.code, name: form.name, parent_id: form.parent_id || null });
      setForm({ code: "", name: "" });
      await load(true);
      toast.success("Đã lưu danh mục");
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader><DialogTitle>Danh mục sản phẩm</DialogTitle></DialogHeader>
        <div className="flex items-end gap-2">
          <Field label="Mã" className="w-28"><Input value={form.code} onChange={(e) => setForm({ ...form, code: e.target.value })} /></Field>
          <Field label="Tên danh mục" className="flex-1"><Input value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} onKeyDown={(e) => e.key === "Enter" && save()} /></Field>
          <Button onClick={save}>{form.id ? "Lưu" : "Thêm"}</Button>
        </div>
        <div className="max-h-80 overflow-auto">
          <DataTable
            dense
            rows={categories}
            columns={[
              { key: "code", header: "Mã", className: "font-mono text-xs" },
              { key: "name", header: "Tên" },
              { key: "product_count", header: "SP", align: "right" },
              {
                key: "_a", header: "", render: (r) => (
                  <div className="flex justify-end gap-1">
                    <Button variant="ghost" size="icon" className="size-7" onClick={() => setForm(r)}><Pencil className="size-3.5" /></Button>
                    <ConfirmButton variant="ghost" size="icon" className="size-7" title={`Xoá danh mục ${r.name}?`} destructive confirmLabel="Xoá"
                      onConfirm={async () => { try { await call("categories.delete", { id: r.id }); await load(true); } catch (e) { toast.error(errorMessage(e)); } }}>
                      <Trash2 className="size-3.5" />
                    </ConfirmButton>
                  </div>
                ),
              },
            ]}
          />
        </div>
      </DialogContent>
    </Dialog>
  );
}
