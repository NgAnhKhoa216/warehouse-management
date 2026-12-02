import { useCallback, useEffect, useState } from "react";
import { call } from "@/lib/api";
import { ROLES, START_PAGE } from "@/lib/kho";
import { ChangePasswordSheet, ConnectionErrorPage, ForcedPasswordChange, LoginPage, SetupPage } from "@/pages/auth";
import { DanhMucPage, HeThongPage } from "@/pages/admin";
import { CaLamViecPage, ChuyenPage, DieuChinhPage, KhoPage, KhuPage, KhuCuaToiPage, KiemKePage } from "@/pages/ops";
import { BaoCaoPage, LichSuPage } from "@/pages/reports";
import { MuonTraPage } from "@/pages/muontra";
import { useAuth } from "@/stores/auth";
import type { Employee, Location, Product, User } from "@/types";
import { AppCtx, Empty, Toasts, toastError } from "@/ui";

// Menu as in the demo; visibility follows the permissions the backend reports (checked again in Rust).
const PAGES: { key: string; label: string; icon: string; perm: string | null; C: () => React.ReactNode }[] = [
  { key: "calam", label: "Ca làm việc", icon: "◷", perm: "ca.chot_khac", C: CaLamViecPage },
  { key: "ca", label: "Khu của tôi", icon: "◉", perm: "ca.cua_toi", C: KhuCuaToiPage },
  { key: "kho", label: "Kho tổng", icon: "▦", perm: "kho.van_hanh", C: KhoPage },
  { key: "khu", label: "Theo khu", icon: "◧", perm: "kho.van_hanh", C: KhuPage },
  { key: "chuyen", label: "Luân chuyển", icon: "⇄", perm: "kho.van_hanh", C: ChuyenPage },
  { key: "muontra", label: "Mượn – trả", icon: "⇆", perm: "phieu.MUON_VAO", C: MuonTraPage },
  { key: "kiemke", label: "Kiểm kê", icon: "✓", perm: "kiemke", C: KiemKePage },
  { key: "chinh", label: "Điều chỉnh", icon: "±", perm: "phieu.DIEU_CHINH", C: DieuChinhPage },
  { key: "baocao", label: "Báo cáo", icon: "▤", perm: "baocao.xem", C: BaoCaoPage },
  { key: "lichsu", label: "Lịch sử", icon: "☰", perm: null, C: LichSuPage },
  { key: "danhmuc", label: "Danh mục", icon: "⚙", perm: "danhmuc.xem", C: DanhMucPage },
  { key: "hethong", label: "Hệ thống", icon: "⛁", perm: "he_thong", C: HeThongPage },
];

export default function App() {
  const { loading, needsSetup, user, error, errorCode, refresh } = useAuth();
  useEffect(() => {
    refresh();
  }, [refresh]);
  let body: React.ReactNode;
  if (loading) body = <div className="login"><p style={{ color: "#fff" }}>Đang khởi động…</p></div>;
  else if (error && !user) body = <ConnectionErrorPage message={error} code={errorCode} onRetry={refresh} />;
  else if (needsSetup) body = <SetupPage />;
  else if (!user) body = <LoginPage />;
  else if (user.must_change_password) body = <ForcedPasswordChange />;
  else body = <Shell key={user.id} user={user} />;
  return (
    <>
      {body}
      <Toasts />
    </>
  );
}

function Shell({ user }: { user: User }) {
  const logout = useAuth((s) => s.logout);
  const [refs, setRefs] = useState<{ products: Product[]; locations: Location[]; branches: Location[]; employees: Employee[] } | null>(null);
  const [page, setPage] = useState<string | null>(null);
  const [pwOpen, setPwOpen] = useState(false);
  const reloadRefs = useCallback(async () => {
    const [products, all, employees] = await Promise.all([
      call<Product[]>("danhmuc.products"),
      call<Location[]>("danhmuc.locations"),
      call<Employee[]>("danhmuc.employees"),
    ]);
    setRefs({ products, employees, locations: all.filter((l) => l.loai !== "CHI_NHANH"), branches: all.filter((l) => l.loai === "CHI_NHANH") });
  }, []);
  useEffect(() => {
    reloadRefs().catch(toastError);
  }, [reloadRefs]);

  const can = (p: string) => user.permissions.includes(p);
  const pages = PAGES.filter((p) => !p.perm || can(p.perm));
  const start = START_PAGE[user.role ?? ""];
  const current = pages.find((p) => p.key === page) ?? pages.find((p) => p.key === start) ?? pages[0];
  const name = user.full_name || user.username;

  return (
    <div className="shell">
      <nav className="nav" aria-label="Chức năng">
        <div className="nav-brand">Kho chi nhánh</div>
        {pages.map((p) => (
          <button key={p.key} className={p.key === current.key ? "nav-item is-on" : "nav-item"} aria-current={p.key === current.key ? "page" : undefined} onClick={() => setPage(p.key)}>
            <span className="nav-icon" aria-hidden="true">{p.icon}</span>
            <span>{p.label}</span>
          </button>
        ))}
        <div className="nav-user">
          <b>{name}</b>
          <small>{ROLES[user.role ?? ""] ?? ""}</small>
          <button className="btn btn-ghost" onClick={() => setPwOpen(true)}>Đổi mật khẩu</button>
          <button className="btn btn-ghost" onClick={() => logout()}>Đăng xuất</button>
        </div>
      </nav>
      <header className="topbar">
        <span className="topbar-title">{current.label}</span>
        <button className="topbar-user" onClick={() => logout()} aria-label="Đăng xuất">{name} · Thoát</button>
      </header>
      <main className="main">
        {refs ? (
          <AppCtx.Provider value={{ user, ...refs, reloadRefs, can }}>
            <current.C key={current.key} />
          </AppCtx.Provider>
        ) : <div className="page"><Empty>Đang tải danh mục…</Empty></div>}
      </main>
      <ChangePasswordSheet open={pwOpen} onClose={() => setPwOpen(false)} />
    </div>
  );
}
