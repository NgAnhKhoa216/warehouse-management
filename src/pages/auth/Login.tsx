import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { Loader2, Warehouse } from "lucide-react";
import { z } from "zod";
import { Field } from "@/components/common";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { call, errorMessage, isTauri } from "@/lib/api";
import { useAuth } from "@/stores/auth";
import type { User } from "@/types";

const loginSchema = z.object({
  username: z.string().trim().min(1, "Nhập tên đăng nhập"),
  password: z.string().min(1, "Nhập mật khẩu"),
});

const setupSchema = z
  .object({
    company_name: z.string().trim().min(1, "Nhập tên công ty"),
    full_name: z.string().trim().min(1, "Nhập họ tên"),
    username: z.string().trim().min(3, "Ít nhất 3 ký tự").regex(/^[\p{L}\d._-]+$/u, "Chỉ gồm chữ, số, . _ -"),
    password: z.string().min(8, "Ít nhất 8 ký tự").regex(/\d/, "Cần có chữ số").regex(/\p{L}/u, "Cần có chữ cái"),
    confirm: z.string(),
  })
  .refine((v) => v.password === v.confirm, { path: ["confirm"], message: "Mật khẩu xác nhận không khớp" });

function Shell({ title, subtitle, children }: { title: string; subtitle: string; children: React.ReactNode }) {
  const version = useAuth((s) => s.version);
  return (
    <div className="bg-muted/40 grid min-h-full place-items-center p-6">
      <div className="bg-card w-full max-w-sm rounded-xl border p-7 shadow-sm">
        <div className="mb-6 flex items-center gap-3">
          <div className="bg-primary text-primary-foreground grid size-10 place-items-center rounded-lg">
            <Warehouse className="size-5" />
          </div>
          <div>
            <h1 className="text-lg font-semibold">{title}</h1>
            <p className="text-muted-foreground text-sm">{subtitle}</p>
          </div>
        </div>
        {children}
        <p className="text-muted-foreground mt-6 text-center text-xs">Phần mềm Quản Lý Kho {version && `v${version}`} · chạy offline</p>
      </div>
    </div>
  );
}

export function LoginPage() {
  const setUser = useAuth((s) => s.setUser);
  const [error, setError] = useState<string | null>(null);
  const f = useForm<z.infer<typeof loginSchema>>({ resolver: zodResolver(loginSchema), defaultValues: { username: "", password: "" } });
  const submit = f.handleSubmit(async (v) => {
    setError(null);
    try {
      setUser(await call<User>("auth.login", v));
    } catch (e) {
      setError(errorMessage(e));
    }
  });
  return (
    <Shell title="Đăng nhập" subtitle="Quản lý kho hàng">
      <form onSubmit={submit} className="grid gap-4">
        <Field label="Tên đăng nhập" error={f.formState.errors.username?.message}>
          <Input autoFocus autoComplete="username" {...f.register("username")} />
        </Field>
        <Field label="Mật khẩu" error={f.formState.errors.password?.message}>
          <Input type="password" autoComplete="current-password" {...f.register("password")} />
        </Field>
        {error && <p className="bg-destructive/10 text-destructive rounded-md px-3 py-2 text-sm">{error}</p>}
        <Button type="submit" disabled={f.formState.isSubmitting}>
          {f.formState.isSubmitting && <Loader2 className="animate-spin" />} Đăng nhập
        </Button>
      </form>
    </Shell>
  );
}

export function SetupPage() {
  const setUser = useAuth((s) => s.setUser);
  const refresh = useAuth((s) => s.refresh);
  const [error, setError] = useState<string | null>(null);
  const f = useForm<z.infer<typeof setupSchema>>({
    resolver: zodResolver(setupSchema),
    defaultValues: { company_name: "", full_name: "", username: "admin", password: "", confirm: "" },
  });
  const e = f.formState.errors;
  const submit = f.handleSubmit(async (v) => {
    setError(null);
    try {
      setUser(await call<User>("auth.setup", v));
      await refresh();
    } catch (err) {
      setError(errorMessage(err));
    }
  });
  return (
    <Shell title="Thiết lập lần đầu" subtitle="Tạo tài khoản quản trị viên">
      <form onSubmit={submit} className="grid gap-3">
        <Field label="Tên công ty" error={e.company_name?.message}><Input autoFocus {...f.register("company_name")} /></Field>
        <Field label="Họ tên quản trị viên" error={e.full_name?.message}><Input {...f.register("full_name")} /></Field>
        <Field label="Tên đăng nhập" error={e.username?.message}><Input {...f.register("username")} /></Field>
        <Field label="Mật khẩu" error={e.password?.message} hint="Ít nhất 8 ký tự, có chữ và số"><Input type="password" autoComplete="new-password" {...f.register("password")} /></Field>
        <Field label="Nhập lại mật khẩu" error={e.confirm?.message}><Input type="password" autoComplete="new-password" {...f.register("confirm")} /></Field>
        {error && <p className="bg-destructive/10 text-destructive rounded-md px-3 py-2 text-sm">{error}</p>}
        <Button type="submit" disabled={f.formState.isSubmitting}>
          {f.formState.isSubmitting && <Loader2 className="animate-spin" />} Bắt đầu sử dụng
        </Button>
      </form>
    </Shell>
  );
}

type ShellStatus = { ready: boolean; data_dir: string; can_setup: boolean };

export function ConnectionErrorPage({ message, code, onRetry }: { message: string; code: string | null; onRetry: () => void }) {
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
  return (
    <Shell title={code === "NOT_CONFIGURED" ? "Chưa cài đặt cơ sở dữ liệu" : "Không kết nối được cơ sở dữ liệu"} subtitle="Ứng dụng cần dịch vụ PostgreSQL cục bộ">
      <div className="grid gap-3 text-sm">
        <p className="bg-destructive/10 text-destructive rounded-md px-3 py-2">{message}</p>
        {code === "NOT_CONFIGURED" ? (
          <p className="text-muted-foreground">Bấm <b>Cài đặt cơ sở dữ liệu</b> để cài PostgreSQL đi kèm thành dịch vụ Windows (cần quyền quản trị). Nếu máy đã có cài đặt trước đó, dữ liệu cũ được giữ nguyên.</p>
        ) : (
          <ol className="text-muted-foreground list-decimal space-y-1 pl-5">
            <li>Mở <b>Services</b> (Win+R → services.msc), tìm <b>WMS-PostgreSQL</b> và bấm <b>Start</b>.</li>
            <li>Nếu dịch vụ không khởi động được, bấm <b>Sửa cài đặt cơ sở dữ liệu</b> bên dưới (dữ liệu được giữ nguyên).</li>
            <li>Xem nhật ký tại <code>{`${dataDir}\\logs`}</code>.</li>
          </ol>
        )}
        {setupError && <p className="bg-destructive/10 text-destructive rounded-md px-3 py-2">{setupError}</p>}
        {shell?.can_setup && (
          <Button onClick={setup} disabled={!!busy}>
            {busy === "setup" && <Loader2 className="animate-spin" />} {code === "NOT_CONFIGURED" ? "Cài đặt cơ sở dữ liệu" : "Sửa cài đặt cơ sở dữ liệu"}
          </Button>
        )}
        <Button variant={shell?.can_setup ? "outline" : "default"} onClick={retry} disabled={!!busy}>
          {busy === "retry" && <Loader2 className="animate-spin" />} Thử lại
        </Button>
      </div>
    </Shell>
  );
}
