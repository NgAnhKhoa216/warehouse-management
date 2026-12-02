// Danh mục (sản phẩm, kho & khu/lầu, nhân viên + tài khoản) and Hệ thống (sao lưu, dữ liệu mẫu, nhật ký).
import { useEffect, useState } from "react";
import { call, errorMessage } from "@/lib/api";
import { pickDirectory, pickOpenPath, pickSavePath } from "@/lib/files";
import { ROLES, dateTime } from "@/lib/kho";
import { useAuth } from "@/stores/auth";
import type { Row } from "@/types";
import { Empty, Field, Sheet, Tabs, toast, toastError, useApp, useLoad } from "@/ui";

// ================= Danh mục =================
type Kind = "sp" | "khu" | "cn" | "nv";
const KINDS: Record<Kind, { data: "products" | "locations" | "branches" | "employees"; save: string; title: string; line: (r: Row) => [string, string] }> = {
  sp: { data: "products", save: "danhmuc.save_product", title: "sản phẩm", line: (r) => [r.ten_hang, `${r.ma_hang} · ${r.don_vi_tinh}`] },
  khu: {
    data: "locations", save: "danhmuc.save_location", title: "khu/lầu",
    line: (r) => [r.ten, `${r.loai === "KHO_TONG" ? "Kho tổng" : "Khu/lầu bán hàng"}${r.cho_phep_ton_am ? " · cho phép tồn âm" : ""}`],
  },
  cn: { data: "branches", save: "danhmuc.save_location", title: "chi nhánh", line: (r) => [r.ten, "Chi nhánh khác (mượn – trả hàng)"] },
  nv: {
    data: "employees", save: "danhmuc.save_employee", title: "nhân viên",
    line: (r) => [r.ten, `${r.ma_nv}${r.username ? ` · ${r.username} · ${ROLES[r.role] ?? r.role ?? ""}` : " · chưa có tài khoản"}`],
  },
};

export function DanhMucPage() {
  const { can } = useApp();
  const [tab, setTab] = useState<Kind>("sp");
  const edit = can("danhmuc.sua");
  return (
    <div className="page page-flow">
      <header className="page-head">
        <h1>Danh mục</h1>
        {!edit && <p>Chỉ quản trị viên được thêm và sửa.</p>}
      </header>
      <Tabs tabs={[{ value: "sp", label: "Sản phẩm" }, { value: "khu", label: "Kho & khu/lầu" }, { value: "cn", label: "Chi nhánh khác" }, { value: "nv", label: "Nhân viên" }]} value={tab} onChange={setTab} />
      <Catalog key={tab} kind={tab} edit={edit} />
    </div>
  );
}

function Catalog({ kind, edit }: { kind: Kind; edit: boolean }) {
  const app = useApp();
  const k = KINDS[kind];
  const list = app[k.data] as Row[];
  const [form, setForm] = useState<Row | null>(null);
  const save = async (v: Row) => {
    try {
      await call(k.save, v);
      await app.reloadRefs();
      toast(`Đã lưu ${k.title}`);
      setForm(null);
    } catch (e) {
      toastError(e);
    }
  };
  return (
    <section className="panel">
      {edit && <button className="btn btn-primary" onClick={() => setForm(kind === "nv" ? { role: "NHAN_VIEN" } : kind === "sp" ? { don_vi_tinh: "cái" } : kind === "cn" ? { loai: "CHI_NHANH" } : {})}>Thêm {k.title}</button>}
      <ul className="cat-list">
        {list.map((r) => {
          const [a, b] = k.line(r);
          return (
            <li key={r.id} className={r.dang_hoat_dong ? "" : "is-off"}>
              <div><b>{a}</b><small className="muted">{b}{!r.dang_hoat_dong && " · đã ngưng"}</small></div>
              {edit && (
                <div className="cat-actions">
                  <button className="btn btn-ghost" onClick={() => setForm({ ...r, password: "" })}>Sửa</button>
                  {r.loai !== "KHO_TONG" && <button className="btn btn-ghost" onClick={() => save({ ...r, password: "", dang_hoat_dong: !r.dang_hoat_dong })}>{r.dang_hoat_dong ? "Ngưng" : "Kích hoạt"}</button>}
                </div>
              )}
            </li>
          );
        })}
      </ul>
      {list.length === 0 && <Empty>Chưa có {k.title} nào.</Empty>}
      <Sheet open={!!form} onClose={() => setForm(null)} title={`${form?.id ? "Sửa" : "Thêm"} ${k.title}`}>
        {form && (
          <form className="form" onSubmit={(e) => { e.preventDefault(); save(form); }}>
            {kind === "sp" && (
              <>
                <Field label="Mã hàng"><input className="input" required value={form.ma_hang ?? ""} onChange={(e) => setForm({ ...form, ma_hang: e.target.value })} /></Field>
                <Field label="Tên hàng"><input className="input" required value={form.ten_hang ?? ""} onChange={(e) => setForm({ ...form, ten_hang: e.target.value })} /></Field>
                <Field label="Đơn vị tính"><input className="input" required value={form.don_vi_tinh ?? ""} onChange={(e) => setForm({ ...form, don_vi_tinh: e.target.value })} /></Field>
              </>
            )}
            {kind === "khu" && (
              <>
                <Field label="Tên khu/lầu"><input className="input" required value={form.ten ?? ""} onChange={(e) => setForm({ ...form, ten: e.target.value })} /></Field>
                <label className="check"><input type="checkbox" checked={!!form.cho_phep_ton_am} onChange={(e) => setForm({ ...form, cho_phep_ton_am: e.target.checked })} />Cho phép tồn âm</label>
              </>
            )}
            {kind === "cn" && (
              <Field label="Tên chi nhánh"><input className="input" required value={form.ten ?? ""} onChange={(e) => setForm({ ...form, ten: e.target.value })} /></Field>
            )}
            {kind === "nv" && (
              <>
                {!form.id && <Field label="Mã nhân viên"><input className="input" required value={form.ma_nv ?? ""} onChange={(e) => setForm({ ...form, ma_nv: e.target.value })} /></Field>}
                <Field label="Họ tên"><input className="input" required value={form.ten ?? ""} onChange={(e) => setForm({ ...form, ten: e.target.value })} /></Field>
                {form.id && form.username ? (
                  <p className="muted">Tài khoản: <b>{form.username}</b></p>
                ) : (
                  <Field label="Tên đăng nhập (để trống nếu không cần tài khoản)">
                    <input className="input" autoComplete="off" value={form.username ?? ""} onChange={(e) => setForm({ ...form, username: e.target.value })} />
                  </Field>
                )}
                {(form.username || form.id) && (
                  <>
                    <Field label={form.id && list.find((x) => x.id === form.id)?.username ? "Đặt lại mật khẩu (để trống nếu giữ nguyên)" : "Mật khẩu tạm thời"}>
                      <input className="input" type="password" autoComplete="new-password" value={form.password ?? ""} onChange={(e) => setForm({ ...form, password: e.target.value })} />
                    </Field>
                    <Field label="Vai trò">
                      <select className="input" value={form.role ?? "NHAN_VIEN"} onChange={(e) => setForm({ ...form, role: e.target.value })}>
                        {Object.entries(ROLES).map(([v, l]) => <option key={v} value={v}>{l}</option>)}
                      </select>
                    </Field>
                    <p className="muted"><small>Người dùng phải đổi mật khẩu ở lần đăng nhập đầu tiên (và sau khi được đặt lại).</small></p>
                  </>
                )}
              </>
            )}
            <button className="btn btn-primary btn-xl" type="submit">Lưu</button>
          </form>
        )}
      </Sheet>
    </section>
  );
}

// ================= Hệ thống =================
const BACKUP_FILTER = [{ name: "Bản sao lưu", extensions: ["wmsbak", "backup", "dump"] }];
const mb = (b: number) => `${(b / 1024 / 1024).toFixed(2)} MB`;

export function HeThongPage() {
  const app = useApp();
  const settings = useLoad(() => call<Row>("settings.get"), []);
  const backups = useLoad(() => call<Row>("backup.list"), []);
  const health = useLoad(() => call<Row>("system.health"), []);
  const [bk, setBk] = useState<Row>({});
  const [restoreFile, setRestoreFile] = useState<string | null>(null);
  const [integrity, setIntegrity] = useState<Row | null>(null);
  const [tab, setTab] = useState("backup");
  const [confirmSample, setConfirmSample] = useState(false);
  useEffect(() => { if (settings.data) setBk(settings.data.backup ?? {}); }, [settings.data]);

  const backupNow = async (choose: boolean) => {
    let path: string | null = null;
    if (choose) {
      path = await pickSavePath(`kho-${new Date().toLocaleDateString("sv-SE")}.wmsbak`, BACKUP_FILTER);
      if (!path) return;
    }
    toast("Đang sao lưu…");
    try {
      const r = await call<Row>("backup.create", path ? { path } : {});
      toast(`Đã sao lưu (${mb(r.size_bytes)}): ${r.path}`);
      backups.reload();
      settings.reload();
    } catch (e) {
      toastError(e);
    }
  };
  const saveBackup = async () => {
    try {
      await call("settings.update", {
        key: "backup",
        value: { auto_enabled: !!bk.auto_enabled, interval_hours: Math.max(1, Number(bk.interval_hours) || 24), keep_last: Math.max(1, Number(bk.keep_last) || 14), directory: bk.directory || null },
      });
      toast("Đã lưu cài đặt sao lưu");
      settings.reload();
      backups.reload();
    } catch (e) {
      toastError(e);
    }
  };
  const sample = async () => {
    setConfirmSample(false);
    try {
      const r = await call<Row>("system.sample_data");
      await app.reloadRefs();
      toast(`Đã nạp dữ liệu mẫu. Tài khoản nv01, nv02, nv03, thukho, quanly — mật khẩu tạm "${r.password}", phải đổi khi đăng nhập lần đầu.`);
    } catch (e) {
      toastError(e);
    }
  };

  return (
    <div className="page page-flow">
      <header className="page-head"><h1>Hệ thống</h1><p>Sao lưu, khôi phục, kiểm tra dữ liệu và nhật ký.</p></header>
      <Tabs tabs={[{ value: "backup", label: "Sao lưu" }, { value: "data", label: "Dữ liệu" }, { value: "audit", label: "Nhật ký" }]} value={tab} onChange={setTab} />
      {tab === "backup" && (
        <div className="grid-2">
          <section className="panel">
            <h2>Sao lưu thủ công</h2>
            <div className="row">
              <button className="btn btn-primary" onClick={() => backupNow(false)}>Sao lưu ngay</button>
              <button className="btn" onClick={() => backupNow(true)}>Sao lưu ra vị trí khác…</button>
              <button className="btn" onClick={async () => setRestoreFile(await pickOpenPath(BACKUP_FILTER))}>Khôi phục từ tệp…</button>
            </div>
            <p className="muted">Lần sao lưu gần nhất: {dateTime(settings.data?.backup?.last_backup_at) || "chưa có"}</p>
          </section>
          <section className="panel">
            <h2>Tự động sao lưu</h2>
            <label className="check"><input type="checkbox" checked={!!bk.auto_enabled} onChange={(e) => setBk({ ...bk, auto_enabled: e.target.checked })} />Tự động sao lưu khi ứng dụng đang chạy</label>
            <div className="row">
              <Field label="Chu kỳ (giờ)"><input className="input" type="number" min={1} value={bk.interval_hours ?? 24} onChange={(e) => setBk({ ...bk, interval_hours: e.target.value })} /></Field>
              <Field label="Giữ lại (bản)"><input className="input" type="number" min={1} value={bk.keep_last ?? 14} onChange={(e) => setBk({ ...bk, keep_last: e.target.value })} /></Field>
            </div>
            <Field label={`Thư mục (mặc định: ${backups.data?.default_directory ?? ""})`}>
              <div className="row">
                <input className="input" style={{ flex: 1 }} value={bk.directory ?? ""} placeholder="Thư mục mặc định" onChange={(e) => setBk({ ...bk, directory: e.target.value })} />
                <button className="btn" type="button" onClick={async () => { const d = await pickDirectory(); if (d) setBk({ ...bk, directory: d }); }}>Chọn…</button>
              </div>
            </Field>
            <button className="btn btn-primary" onClick={saveBackup}>Lưu cài đặt</button>
          </section>
          <section className="panel" style={{ gridColumn: "1 / -1" }}>
            <h2>Các bản sao lưu</h2>
            <p className="muted mono">{backups.data?.directory}</p>
            {!(backups.data?.files ?? []).length ? <Empty>Chưa có bản sao lưu.</Empty> : (
              <div className="table-wrap">
                <table className="table">
                  <thead><tr><th>Tệp</th><th>Thời gian</th><th className="num">Dung lượng</th><th /></tr></thead>
                  <tbody>
                    {backups.data!.files.map((f: Row) => (
                      <tr key={f.path}>
                        <td className="mono">{f.name}</td><td>{dateTime(f.modified)}</td><td className="num">{mb(f.size_bytes)}</td>
                        <td><button className="btn btn-ghost" onClick={() => setRestoreFile(f.path)}>Khôi phục</button></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </section>
        </div>
      )}
      {tab === "data" && (
        <div className="grid-2">
          <section className="panel">
            <h2>Kết nối cơ sở dữ liệu</h2>
            {health.data ? (
              <p className="muted">PostgreSQL {health.data.server_version} · CSDL {health.data.database} · {health.data.latency_ms} ms · {health.data.migrations_applied} migration</p>
            ) : <p className="warn">{health.error ?? "Đang kiểm tra…"}</p>}
          </section>
          <section className="panel">
            <h2>Kiểm tra toàn vẹn</h2>
            <p className="muted">Đối chiếu tồn hiện tại với toàn bộ phiếu đã ghi.</p>
            <button className="btn" onClick={() => call<Row>("baocao.toan_ven").then(setIntegrity, toastError)}>Chạy kiểm tra</button>
            {integrity && (integrity.ok ? <p className="ok-box">✓ Dữ liệu nhất quán</p> : <p className="error-box">✗ Lệch {integrity.mismatches.length} dòng tồn so với phiếu</p>)}
          </section>
          <section className="panel">
            <h2>Dữ liệu mẫu</h2>
            <p className="muted">Nạp 4 khu/lầu, 12 sản phẩm, 5 nhân viên (có tài khoản) và hai ca mẫu giống bản demo. Mọi biến động kho đều được tạo bằng phiếu thật. Chỉ chạy khi chưa có sản phẩm và nhân viên.</p>
            <button className="btn" onClick={() => setConfirmSample(true)}>Nạp dữ liệu mẫu</button>
            <Sheet open={confirmSample} onClose={() => setConfirmSample(false)} title="Nạp dữ liệu mẫu?">
              <div className="confirm-body">
                <p>Các tài khoản mẫu nv01, nv02, nv03, thukho, quanly được tạo với mật khẩu tạm và phải đổi ở lần đăng nhập đầu.</p>
                <button className="btn btn-primary btn-xl" onClick={sample}>Nạp dữ liệu mẫu</button>
              </div>
            </Sheet>
          </section>
        </div>
      )}
      {tab === "audit" && <AuditLog />}
      {restoreFile && <Restore file={restoreFile} onClose={() => { setRestoreFile(null); backups.reload(); }} />}
    </div>
  );
}

const ACTION_VI: Record<string, string> = {
  SETUP: "Thiết lập ban đầu", LOGOUT: "Đăng xuất", PASSWORD_CHANGE: "Đổi mật khẩu", SAVE: "Lưu", CREATE: "Thêm", UPDATE: "Cập nhật",
  OPEN_SHIFT: "Mở ca", CLOSE_SHIFT: "Kết ca", AREA_STAFF: "Phân nhân viên cho khu", SAMPLE_DATA: "Nạp dữ liệu mẫu",
  BACKUP: "Sao lưu", AUTO_BACKUP: "Sao lưu tự động", RESTORE_START: "Bắt đầu khôi phục", RESTORE: "Khôi phục",
};
const ENTITY_VI: Record<string, string> = {
  user: "Tài khoản", product: "Sản phẩm", location: "Kho/khu", employee: "Nhân viên", shift: "Ca", compensation: "Đền hàng",
  setting: "Cài đặt", database: "Cơ sở dữ liệu", system: "Hệ thống",
};
// numeric ids are useful ("Ca #3"); account UUIDs are noise
const entity = (r: Row) => `${ENTITY_VI[r.entity_type] ?? r.entity_type}${r.entity_id && /^\d+$/.test(r.entity_id) ? ` #${r.entity_id}` : ""}`;

function AuditLog() {
  const [which, setWhich] = useState("audit.list");
  const d = useLoad(() => call<Row>(which, { page: 1, page_size: 200 }), [which]);
  const items: Row[] = d.data?.items ?? [];
  return (
    <section className="panel">
      <Tabs tabs={[{ value: "audit.list", label: "Thao tác" }, { value: "logins.list", label: "Đăng nhập" }]} value={which} onChange={setWhich} />
      {d.loading ? <Empty>Đang tải…</Empty> : items.length === 0 ? <Empty>Chưa có dữ liệu.</Empty> : (
        <div className="table-wrap">
          <table className="table">
            <thead>
              {which === "audit.list"
                ? <tr><th>Thời gian</th><th>Người dùng</th><th>Thao tác</th><th>Đối tượng</th></tr>
                : <tr><th>Thời gian</th><th>Tên đăng nhập</th><th>Kết quả</th><th>Lý do</th></tr>}
            </thead>
            <tbody>
              {items.map((r) => which === "audit.list" ? (
                <tr key={r.id}><td>{dateTime(r.occurred_at)}</td><td>{r.username ?? "hệ thống"}</td><td>{ACTION_VI[r.action] ?? r.action}</td><td>{entity(r)}</td></tr>
              ) : (
                <tr key={r.id}><td>{dateTime(r.occurred_at)}</td><td>{r.username}</td><td className={r.success ? "pos" : "neg"}>{r.success ? "Thành công" : "Thất bại"}</td><td>{r.reason ?? ""}</td></tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

function Restore({ file, onClose }: { file: string; onClose: () => void }) {
  const [valid, setValid] = useState<Row | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [confirm, setConfirm] = useState("");
  const [busy, setBusy] = useState(false);
  const refresh = useAuth((s) => s.refresh);
  const { reloadRefs } = useApp();
  useEffect(() => { call<Row>("backup.validate", { path: file }).then(setValid, (e) => setErr(errorMessage(e))); }, [file]);
  const restore = async () => {
    setBusy(true);
    try {
      const r = await call<Row>("backup.restore", { path: file, confirm });
      toast(`Đã khôi phục. Bản sao lưu an toàn trước khi khôi phục: ${r.safety_backup}`);
      await refresh();
      await reloadRefs().catch(() => undefined);
      onClose();
    } catch (e) {
      toastError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Sheet open onClose={() => !busy && onClose()} title="Khôi phục cơ sở dữ liệu" tone="mat">
      <div className="confirm-body">
        <p className="mono">{file}</p>
        {err && <p className="error-box">{err}</p>}
        {valid && <p className="ok-box">✓ Tệp sao lưu hợp lệ ({valid.tables} bảng dữ liệu).</p>}
        <p className="warn">Toàn bộ dữ liệu hiện tại sẽ bị thay thế. Trước khi khôi phục, hệ thống tự tạo một bản sao lưu an toàn; nếu khôi phục lỗi, dữ liệu hiện tại giữ nguyên.</p>
        <Field label='Gõ "RESTORE" để xác nhận'><input className="input" value={confirm} onChange={(e) => setConfirm(e.target.value)} /></Field>
        <button className="btn btn-primary btn-xl" disabled={!valid || confirm !== "RESTORE" || busy} onClick={restore}>{busy ? "Đang khôi phục…" : "Khôi phục"}</button>
      </div>
    </Sheet>
  );
}
