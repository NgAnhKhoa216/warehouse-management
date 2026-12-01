import { useEffect, useState } from "react";
import { Activity, Database, DatabaseBackup, FolderOpen, HardDriveUpload, RotateCcw, ShieldCheck, Sparkles } from "lucide-react";
import { toast } from "sonner";
import { ConfirmButton, DataTable, Field, PageHeader, Section } from "@/components/common";
import { useRefData } from "@/components/pickers";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { useFetch } from "@/hooks/useList";
import { call, errorMessage } from "@/lib/api";
import { pickDirectory, pickOpenPath, pickSavePath } from "@/lib/files";
import { dateTime } from "@/lib/format";
import { useAuth, useCan } from "@/stores/auth";
import type { Row } from "@/types";

const BACKUP_FILTER = [{ name: "WMS backup", extensions: ["wmsbak", "backup", "dump"] }];

export function SystemPage() {
  const canBackup = useCan("backup.manage");
  const refresh = useAuth((s) => s.refresh);
  const settings = useFetch<Row>("settings.get");
  const health = useFetch<Row>("system.health");
  const backups = useFetch<Row>("backup.list", {}, [], canBackup);
  const [company, setCompany] = useState<Row>({});
  const [inv, setInv] = useState<Row>({});
  const [bk, setBk] = useState<Row>({});
  const [integrity, setIntegrity] = useState<Row | null>(null);
  const [restoreFile, setRestoreFile] = useState<string | null>(null);

  useEffect(() => {
    if (settings.data) {
      setCompany(settings.data.company ?? {});
      setInv(settings.data.inventory ?? {});
      setBk(settings.data.backup ?? {});
    }
  }, [settings.data]);

  const saveSetting = async (key: string, value: Row, msg = "Đã lưu cài đặt") => {
    try {
      await call("settings.update", { key, value });
      toast.success(msg);
      settings.reload();
      if (key === "company") refresh();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };

  const backupNow = async (choose: boolean) => {
    let path: string | null | undefined;
    if (choose) {
      path = await pickSavePath(`wms-${new Date().toISOString().slice(0, 10)}.wmsbak`, BACKUP_FILTER);
      if (!path) return;
    }
    const t = toast.loading("Đang sao lưu…");
    try {
      const r = await call<Row>("backup.create", path ? { path } : {});
      toast.success(`Đã sao lưu (${(r.size_bytes / 1024 / 1024).toFixed(2)} MB): ${r.path}`, { id: t });
      backups.reload();
      settings.reload();
    } catch (e) {
      toast.error(errorMessage(e), { id: t });
    }
  };

  const check = async () => {
    try {
      setIntegrity(await call<Row>("reports.integrity"));
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };

  return (
    <div className="mx-auto max-w-[1300px]">
      <PageHeader title="Sao lưu & cài đặt hệ thống" />
      <div className="grid gap-4 lg:grid-cols-2">
        <Section title="Thông tin công ty (in trên chứng từ)">
          <div className="grid grid-cols-2 gap-3">
            <Field label="Tên công ty" className="col-span-2"><Input value={company.name ?? ""} onChange={(e) => setCompany({ ...company, name: e.target.value })} /></Field>
            <Field label="Địa chỉ" className="col-span-2"><Input value={company.address ?? ""} onChange={(e) => setCompany({ ...company, address: e.target.value })} /></Field>
            <Field label="Điện thoại"><Input value={company.phone ?? ""} onChange={(e) => setCompany({ ...company, phone: e.target.value })} /></Field>
            <Field label="Mã số thuế"><Input value={company.tax_id ?? ""} onChange={(e) => setCompany({ ...company, tax_id: e.target.value })} /></Field>
          </div>
          <Button className="mt-3" size="sm" onClick={() => saveSetting("company", company)}>Lưu</Button>
        </Section>

        <Section title="Quy tắc tồn kho">
          <label className="flex items-start gap-2 text-sm">
            <Checkbox className="mt-0.5" checked={!!inv.allow_negative_stock} onCheckedChange={(c) => setInv({ ...inv, allow_negative_stock: !!c })} />
            <span>Cho phép xuất âm kho<br /><span className="text-muted-foreground text-xs">Chỉ áp dụng cho người dùng có quyền "Cho phép xuất vượt tồn" (inventory.negative). Mặc định tắt.</span></span>
          </label>
          <Button className="mt-3" size="sm" onClick={() => saveSetting("inventory", { allow_negative_stock: !!inv.allow_negative_stock })}>Lưu</Button>
          <div className="mt-5 border-t pt-4">
            <div className="mb-2 flex items-center gap-2 text-sm font-medium"><Activity className="size-4" /> Kết nối cơ sở dữ liệu</div>
            {health.data ? (
              <div className="text-muted-foreground grid grid-cols-2 gap-1 text-xs">
                <span>PostgreSQL {health.data.server_version}</span><span>CSDL: {health.data.database}</span>
                <span>Độ trễ: {health.data.latency_ms} ms</span><span>Migrations: {health.data.migrations_applied}</span>
              </div>
            ) : <span className="text-destructive text-xs">Không kết nối được</span>}
            <Button variant="outline" size="sm" className="mt-2" onClick={health.reload}><Database /> Kiểm tra kết nối</Button>
          </div>
        </Section>

        {canBackup && (
          <Section title="Sao lưu" className="lg:col-span-2">
            <div className="flex flex-wrap gap-2">
              <Button size="sm" onClick={() => backupNow(false)}><DatabaseBackup /> Sao lưu ngay</Button>
              <Button size="sm" variant="outline" onClick={() => backupNow(true)}><HardDriveUpload /> Sao lưu ra vị trí khác / ổ ngoài…</Button>
              <Button size="sm" variant="outline" onClick={async () => setRestoreFile(await pickOpenPath(BACKUP_FILTER))}><RotateCcw /> Khôi phục từ file…</Button>
            </div>
            <div className="mt-4 grid gap-3 md:grid-cols-4">
              <label className="flex items-center gap-2 text-sm md:col-span-4"><Checkbox checked={!!bk.auto_enabled} onCheckedChange={(c) => setBk({ ...bk, auto_enabled: !!c })} /> Tự động sao lưu khi ứng dụng đang chạy</label>
              <Field label="Chu kỳ (giờ)"><Input type="number" min={1} value={bk.interval_hours ?? 24} onChange={(e) => setBk({ ...bk, interval_hours: Number(e.target.value) })} /></Field>
              <Field label="Giữ lại (bản)"><Input type="number" min={1} value={bk.keep_last ?? 14} onChange={(e) => setBk({ ...bk, keep_last: Number(e.target.value) })} /></Field>
              <Field label="Thư mục sao lưu" className="md:col-span-2" hint={`Mặc định: ${backups.data?.default_directory ?? ""}`}>
                <div className="flex gap-2">
                  <Input value={bk.directory ?? ""} placeholder="Thư mục mặc định" onChange={(e) => setBk({ ...bk, directory: e.target.value })} />
                  <Button variant="outline" size="icon" onClick={async () => { const d = await pickDirectory(); if (d) setBk({ ...bk, directory: d }); }} aria-label="Chọn thư mục"><FolderOpen /></Button>
                </div>
              </Field>
            </div>
            <div className="mt-3 flex items-center gap-3">
              <Button size="sm" onClick={() => saveSetting("backup", { auto_enabled: !!bk.auto_enabled, interval_hours: Math.max(1, Number(bk.interval_hours) || 24), keep_last: Math.max(1, Number(bk.keep_last) || 14), directory: bk.directory || null })}>Lưu cài đặt sao lưu</Button>
              <span className="text-muted-foreground text-xs">Lần sao lưu gần nhất: {dateTime(settings.data?.backup?.last_backup_at) || "chưa có"}</span>
            </div>
            <h3 className="mt-5 mb-2 text-sm font-semibold">Các bản sao lưu trong {backups.data?.directory}</h3>
            <div className="max-h-72 overflow-auto">
              <DataTable dense rowKey="name" rows={backups.data?.files ?? []} empty="Chưa có bản sao lưu" columns={[
                { key: "name", header: "Tệp", className: "font-mono text-xs" },
                { key: "modified", header: "Thời gian", render: (r) => dateTime(r.modified) },
                { key: "size_bytes", header: "Dung lượng", align: "right", render: (r) => `${(r.size_bytes / 1024 / 1024).toFixed(2)} MB` },
                { key: "_r", header: "", render: (r) => <Button variant="ghost" size="sm" onClick={() => setRestoreFile(r.path)}>Khôi phục</Button> },
              ]} />
            </div>
          </Section>
        )}

        <Section title="Kiểm tra toàn vẹn dữ liệu" actions={<Button size="sm" variant="outline" onClick={check}><ShieldCheck /> Chạy kiểm tra</Button>}>
          <p className="text-muted-foreground text-sm">Đối chiếu số dư tồn kho với toàn bộ sổ kho (ledger), kiểm tra tồn âm và ràng buộc dữ liệu.</p>
          {integrity && (
            <div className={`mt-3 rounded-md border p-3 text-sm ${integrity.ok ? "border-success/40 bg-success/10" : "border-destructive/40 bg-destructive/10"}`}>
              <div className="font-medium">{integrity.ok ? "✓ Dữ liệu nhất quán" : "✗ Phát hiện sai lệch"} <span className="text-muted-foreground text-xs">({dateTime(integrity.checked_at)})</span></div>
              <div className="mt-1 text-xs">Lệch sổ kho: {integrity.ledger_mismatches.length} · Tồn âm: {integrity.negative_balances.length} · Ràng buộc hợp lệ: {integrity.constraints_validated ? "có" : "không"}</div>
              {integrity.negative_balances.length > 0 && <DataTable dense rowKey="sku" rows={integrity.negative_balances} columns={[{ key: "sku", header: "SKU" }, { key: "warehouse_code", header: "Kho" }, { key: "location_code", header: "Vị trí" }, { key: "lot_number", header: "Lô" }, { key: "quantity", header: "SL", align: "right" }]} />}
            </div>
          )}
        </Section>

        <SampleData />
      </div>
      {restoreFile && <RestoreDialog file={restoreFile} onClose={() => { setRestoreFile(null); backups.reload(); }} />}
    </div>
  );
}

function SampleData() {
  const { load } = useRefData();
  return (
    <Section title="Dữ liệu mẫu">
      <p className="text-muted-foreground text-sm">Nạp danh mục, kho, nhà cung cấp, 12 sản phẩm và các chứng từ mẫu để dùng thử. Chỉ chạy được khi chưa có sản phẩm nào.</p>
      <ConfirmButton className="mt-3" size="sm" variant="outline" title="Nạp dữ liệu mẫu?" description="Dữ liệu mẫu được tạo qua đúng quy trình nghiệp vụ (có ghi sổ kho)."
        onConfirm={async () => { try { await call("system.sample_data"); await load(true); toast.success("Đã nạp dữ liệu mẫu"); } catch (e) { toast.error(errorMessage(e)); } }}>
        <Sparkles /> Nạp dữ liệu mẫu
      </ConfirmButton>
    </Section>
  );
}

function RestoreDialog({ file, onClose }: { file: string; onClose: () => void }) {
  const [valid, setValid] = useState<Row | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [confirm, setConfirm] = useState("");
  const [busy, setBusy] = useState(false);
  const refresh = useAuth((s) => s.refresh);
  useEffect(() => {
    call<Row>("backup.validate", { path: file }).then(setValid).catch((e) => setErr(errorMessage(e)));
  }, [file]);
  const restore = async () => {
    setBusy(true);
    try {
      const r = await call<Row>("backup.restore", { path: file, confirm });
      toast.success(`Đã khôi phục. Bản sao lưu an toàn trước khi khôi phục: ${r.safety_backup}`, { duration: 15000 });
      await useRefData.getState().load(true);
      await refresh();
      onClose();
    } catch (e) {
      toast.error(errorMessage(e), { duration: 15000 });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open onOpenChange={(o) => !o && !busy && onClose()}>
      <DialogContent>
        <DialogHeader><DialogTitle>Khôi phục cơ sở dữ liệu</DialogTitle></DialogHeader>
        <div className="grid gap-3 text-sm">
          <div className="bg-muted rounded px-2 py-1 font-mono text-xs break-all">{file}</div>
          {err && <p className="text-destructive">{err}</p>}
          {valid && <p className="text-success">✓ Tệp sao lưu hợp lệ ({valid.tables} bảng dữ liệu).</p>}
          <div className="border-destructive/40 bg-destructive/10 rounded-md border p-3">
            <b>Toàn bộ dữ liệu hiện tại sẽ bị thay thế</b> bằng dữ liệu trong tệp sao lưu. Trước khi khôi phục, hệ thống tự tạo một bản sao lưu an toàn của dữ liệu hiện tại.
            Quá trình khôi phục chạy trong một giao dịch: nếu lỗi, dữ liệu hiện tại giữ nguyên.
          </div>
          <Field label='Gõ "RESTORE" để xác nhận'><Input value={confirm} onChange={(e) => setConfirm(e.target.value)} /></Field>
        </div>
        <DialogFooter>
          <Button variant="outline" disabled={busy} onClick={onClose}>Huỷ</Button>
          <Button variant="destructive" disabled={!valid || confirm !== "RESTORE" || busy} onClick={restore}>{busy ? "Đang khôi phục…" : "Khôi phục"}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
