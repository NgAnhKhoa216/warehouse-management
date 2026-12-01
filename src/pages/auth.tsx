// Login, first-run setup, database connection problems and password change, in the demo's login style.
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { call, errorMessage, isTauri } from "@/lib/api";
import { useAuth } from "@/stores/auth";
import type { User } from "@/types";
import { Field, Sheet, toast } from "@/ui";

function Card({ title, lead, children }: { title: string; lead: string; children: React.ReactNode }) {
  const version = useAuth((s) => s.version);
  return (
    <div className="login">
      <div className="login-card">
        <h1>{title}</h1>
        <p className="muted">{lead}</p>
        {children}
        <p className="login-foot">Kho chi nhánh {version && `v${version}`} · chạy offline trên máy này</p>
      </div>
    </div>
  );
}

export function LoginPage() {
  const setUser = useAuth((s) => s.setUser);
  const [f, setF] = useState({ username: "", password: "" });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      setUser(await call<User>("auth.login", { username: f.username.trim(), password: f.password }));
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card title="Kho chi nhánh" lead="Đăng nhập để bắt đầu ca hoặc quản lý kho.">
      <form className="form" onSubmit={submit}>
        <Field label="Tên đăng nhập"><input className="input" autoFocus autoComplete="username" required value={f.username} onChange={(e) => setF({ ...f, username: e.target.value })} /></Field>
        <Field label="Mật khẩu"><input className="input" type="password" autoComplete="current-password" required value={f.password} onChange={(e) => setF({ ...f, password: e.target.value })} /></Field>
        {error && <p className="error-box">{error}</p>}
        <button className="btn btn-primary btn-xl" disabled={busy}>{busy ? "Đang đăng nhập…" : "Đăng nhập"}</button>
      </form>
    </Card>
  );
}

const pwProblem = (p: string, confirm: string) =>
  p.length < 8 ? "Mật khẩu phải có ít nhất 8 ký tự" : !/\d/.test(p) || !/\p{L}/u.test(p) ? "Mật khẩu phải có cả chữ và số" : p !== confirm ? "Mật khẩu nhập lại không khớp" : null;

export function SetupPage() {
  const setUser = useAuth((s) => s.setUser);
  const refresh = useAuth((s) => s.refresh);
  const [f, setF] = useState({ company_name: "", full_name: "", username: "admin", password: "", confirm: "" });
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    const p = pwProblem(f.password, f.confirm);
    if (p) return setError(p);
    setBusy(true);
    setError(null);
    try {
      setUser(await call<User>("auth.setup", { company_name: f.company_name.trim(), full_name: f.full_name.trim(), username: f.username.trim(), password: f.password }));
      await refresh();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };
  const set = (k: keyof typeof f) => (e: React.ChangeEvent<HTMLInputElement>) => setF({ ...f, [k]: e.target.value });
  return (
    <Card title="Thiết lập lần đầu" lead="Tạo tài khoản quản trị viên cho máy này.">
      <form className="form" onSubmit={submit}>
        <Field label="Tên chi nhánh / cửa hàng"><input className="input" autoFocus required value={f.company_name} onChange={set("company_name")} /></Field>
        <Field label="Họ tên quản trị viên"><input className="input" required value={f.full_name} onChange={set("full_name")} /></Field>
        <Field label="Tên đăng nhập"><input className="input" required minLength={3} value={f.username} onChange={set("username")} /></Field>
        <Field label="Mật khẩu (ít nhất 8 ký tự, có chữ và số)"><input className="input" type="password" autoComplete="new-password" required value={f.password} onChange={set("password")} /></Field>
        <Field label="Nhập lại mật khẩu"><input className="input" type="password" autoComplete="new-password" required value={f.confirm} onChange={set("confirm")} /></Field>
        {error && <p className="error-box">{error}</p>}
        <button className="btn btn-primary btn-xl" disabled={busy}>{busy ? "Đang tạo…" : "Bắt đầu sử dụng"}</button>
      </form>
    </Card>
  );
}

type ShellStatus = { ready: boolean; data_dir: string; can_setup: boolean };

export function ConnectionErrorPage({ message, code, onRetry }: { message: string; code: string | null; onRetry: () => Promise<void> }) {
  const [busy, setBusy] = useState<"retry" | "setup" | null>(null);
  const [shell, setShell] = useState<ShellStatus | null>(null);
  const [setupError, setSetupError] = useState<string | null>(null);
  useEffect(() => {
    if (isTauri()) invoke<ShellStatus>("shell_status").then(setShell).catch(() => undefined);
  }, []);
  const retry = async () => {
    setBusy("retry");
    if (isTauri()) await invoke("shell_retry").catch(() => undefined);
    await onRetry();
    setBusy(null);
  };
  const setup = async () => {
    setBusy("setup");
    setSetupError(null);
    try {
      await invoke("shell_setup_database");
      await onRetry();
    } catch (e) {
      setSetupError(errorMessage(e));
    }
    setBusy(null);
  };
  const dataDir = shell?.data_dir ?? "C:\\ProgramData\\WarehouseManagement";
  const notConfigured = code === "NOT_CONFIGURED";
  return (
    <Card title={notConfigured ? "Chưa cài đặt cơ sở dữ liệu" : "Không kết nối được cơ sở dữ liệu"} lead="Ứng dụng cần dịch vụ PostgreSQL cục bộ trên máy này.">
      <p className="error-box">{message}</p>
      {notConfigured ? (
        <p className="muted">Bấm <b>Cài đặt cơ sở dữ liệu</b> để cài PostgreSQL đi kèm thành dịch vụ Windows (cần quyền quản trị). Dữ liệu cũ trên máy (nếu có) được giữ nguyên.</p>
      ) : (
        <ol className="muted">
          <li>Mở <b>Services</b> (Win+R → services.msc), tìm <b>WMS-PostgreSQL</b> và bấm <b>Start</b>.</li>
          <li>Nếu dịch vụ không khởi động được, bấm <b>Sửa cài đặt cơ sở dữ liệu</b> (dữ liệu được giữ nguyên).</li>
          <li>Xem nhật ký tại <code>{`${dataDir}\\logs`}</code>.</li>
        </ol>
      )}
      {setupError && <p className="error-box">{setupError}</p>}
      {shell?.can_setup && (
        <button className="btn btn-primary btn-xl" onClick={setup} disabled={!!busy}>
          {busy === "setup" ? "Đang cài đặt…" : notConfigured ? "Cài đặt cơ sở dữ liệu" : "Sửa cài đặt cơ sở dữ liệu"}
        </button>
      )}
      <button className={shell?.can_setup ? "btn btn-xl" : "btn btn-primary btn-xl"} onClick={retry} disabled={!!busy}>{busy === "retry" ? "Đang thử lại…" : "Thử lại"}</button>
    </Card>
  );
}

function ChangePasswordForm({ forced, onDone }: { forced?: boolean; onDone: () => void }) {
  const refresh = useAuth((s) => s.refresh);
  const [f, setF] = useState({ current_password: "", new_password: "", confirm: "" });
  const [error, setError] = useState<string | null>(null);
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    const p = pwProblem(f.new_password, f.confirm);
    if (p) return setError(p);
    try {
      await call("auth.change_password", { current_password: f.current_password, new_password: f.new_password });
      toast("Đã đổi mật khẩu");
      await refresh();
      onDone();
    } catch (err) {
      setError(errorMessage(err));
    }
  };
  return (
    <form className="form" onSubmit={submit}>
      <Field label={forced ? "Mật khẩu tạm thời" : "Mật khẩu hiện tại"}><input className="input" type="password" autoFocus required value={f.current_password} onChange={(e) => setF({ ...f, current_password: e.target.value })} /></Field>
      <Field label="Mật khẩu mới (ít nhất 8 ký tự, có chữ và số)"><input className="input" type="password" autoComplete="new-password" required value={f.new_password} onChange={(e) => setF({ ...f, new_password: e.target.value })} /></Field>
      <Field label="Nhập lại mật khẩu mới"><input className="input" type="password" autoComplete="new-password" required value={f.confirm} onChange={(e) => setF({ ...f, confirm: e.target.value })} /></Field>
      {error && <p className="error-box">{error}</p>}
      <button className="btn btn-primary btn-xl" type="submit">Đổi mật khẩu</button>
    </form>
  );
}

export function ForcedPasswordChange() {
  const logout = useAuth((s) => s.logout);
  return (
    <Card title="Đặt mật khẩu mới" lead="Tài khoản đang dùng mật khẩu tạm thời. Vui lòng đặt mật khẩu mới để tiếp tục.">
      <ChangePasswordForm forced onDone={() => undefined} />
      <button className="btn btn-ghost" onClick={() => logout()}>Đăng xuất</button>
    </Card>
  );
}

export function ChangePasswordSheet({ open, onClose }: { open: boolean; onClose: () => void }) {
  return (
    <Sheet open={open} onClose={onClose} title="Đổi mật khẩu">
      {open && <ChangePasswordForm onDone={onClose} />}
    </Sheet>
  );
}
