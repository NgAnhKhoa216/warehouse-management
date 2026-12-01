import { useEffect, useState } from "react";
import { NavLink, Outlet, useNavigate } from "react-router-dom";
import {
  ArrowDownToLine, ArrowLeftRight, ArrowUpFromLine, Boxes, ClipboardCheck, ClipboardList, DatabaseBackup, FileBarChart, KeyRound,
  LayoutDashboard, LogOut, Monitor, Moon, Package, PanelLeftClose, PanelLeftOpen, ShoppingCart, SlidersHorizontal, Sun, Truck, Users, Warehouse,
} from "lucide-react";
import { Kbd } from "@/components/common";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { useHotkey } from "@/hooks/useHotkey";
import { ROLE_NAMES } from "@/lib/labels";
import { cn } from "@/lib/utils";
import { ChangePasswordDialog } from "@/pages/auth/ChangePassword";
import { useAuth } from "@/stores/auth";
import { useTheme } from "@/stores/theme";

type NavItem = { to: string; label: string; icon: React.ElementType; perm: string; key?: string };
const NAV: { group: string; items: NavItem[] }[] = [
  { group: "", items: [{ to: "/", label: "Tổng quan", icon: LayoutDashboard, perm: "dashboard.view", key: "1" }] },
  {
    group: "Nghiệp vụ kho",
    items: [
      { to: "/receipts", label: "Nhập kho", icon: ArrowDownToLine, perm: "inventory.view", key: "2" },
      { to: "/issues", label: "Xuất kho", icon: ArrowUpFromLine, perm: "inventory.view", key: "3" },
      { to: "/transfers", label: "Chuyển kho", icon: ArrowLeftRight, perm: "inventory.view", key: "4" },
      { to: "/adjustments", label: "Điều chỉnh", icon: SlidersHorizontal, perm: "inventory.view" },
      { to: "/counts", label: "Kiểm kê", icon: ClipboardCheck, perm: "inventory.view" },
      { to: "/inventory", label: "Tồn kho", icon: Boxes, perm: "inventory.view", key: "5" },
    ],
  },
  {
    group: "Mua hàng",
    items: [
      { to: "/purchase-orders", label: "Đơn mua hàng", icon: ShoppingCart, perm: "po.view", key: "6" },
      { to: "/suppliers", label: "Nhà cung cấp", icon: Truck, perm: "suppliers.view" },
    ],
  },
  {
    group: "Danh mục",
    items: [
      { to: "/products", label: "Sản phẩm", icon: Package, perm: "products.view", key: "7" },
      { to: "/warehouses", label: "Kho & vị trí", icon: Warehouse, perm: "warehouses.view" },
    ],
  },
  {
    group: "Báo cáo & hệ thống",
    items: [
      { to: "/reports", label: "Báo cáo", icon: FileBarChart, perm: "reports.view", key: "8" },
      { to: "/users", label: "Người dùng", icon: Users, perm: "users.manage" },
      { to: "/audit", label: "Nhật ký", icon: ClipboardList, perm: "audit.view" },
      { to: "/system", label: "Sao lưu & cài đặt", icon: DatabaseBackup, perm: "settings.manage" },
    ],
  },
];

export function AppLayout() {
  const { user, logout, company, can } = useAuth();
  const { mode, setMode } = useTheme();
  const navigate = useNavigate();
  const [collapsed, setCollapsed] = useState(() => {
    try {
      return localStorage.getItem("wms.sidebar") === "1";
    } catch {
      return false;
    }
  });
  const [pwOpen, setPwOpen] = useState(false);
  useEffect(() => {
    try {
      localStorage.setItem("wms.sidebar", collapsed ? "1" : "0");
    } catch {
      /* ignore */
    }
  }, [collapsed]);

  // Alt+1..8 jumps to the main modules; "/" focuses the page search box.
  NAV.flatMap((g) => g.items).forEach((i) => {
    // eslint-disable-next-line react-hooks/rules-of-hooks
    useHotkey(`alt+${i.key ?? "_none"}`, () => i.key && can(i.perm) && navigate(i.to), !!i.key);
  });
  useHotkey("/", () => (document.querySelector("[data-search]") as HTMLInputElement | null)?.focus());
  useHotkey("ctrl+b", () => setCollapsed((c) => !c));

  const ThemeIcon = mode === "dark" ? Moon : mode === "light" ? Sun : Monitor;
  return (
    <div className="flex h-full">
      <aside className={cn("no-print bg-sidebar text-sidebar-foreground flex shrink-0 flex-col transition-[width]", collapsed ? "w-14" : "w-60")}>
        <div className="border-sidebar-border flex h-14 items-center gap-2 border-b px-3">
          <div className="bg-primary text-primary-foreground grid size-8 shrink-0 place-items-center rounded-md">
            <Warehouse className="size-4" />
          </div>
          {!collapsed && (
            <div className="min-w-0 leading-tight">
              <div className="truncate text-sm font-semibold text-white">Quản Lý Kho</div>
              <div className="truncate text-[11px] opacity-60">{company.name || "WMS"}</div>
            </div>
          )}
        </div>
        <nav className="flex-1 overflow-y-auto p-2">
          {NAV.map((g) => {
            const items = g.items.filter((i) => can(i.perm));
            if (!items.length) return null;
            return (
              <div key={g.group} className="mb-2">
                {g.group && !collapsed && <div className="px-2 pt-2 pb-1 text-[11px] font-medium tracking-wide uppercase opacity-50">{g.group}</div>}
                {items.map((i) => (
                  <NavLink
                    key={i.to}
                    to={i.to}
                    end={i.to === "/"}
                    title={collapsed ? i.label : i.key ? `${i.label} (Alt+${i.key})` : i.label}
                    className={({ isActive }) =>
                      cn(
                        "flex h-9 items-center gap-2.5 rounded-md px-2.5 text-sm transition-colors",
                        isActive ? "bg-sidebar-accent font-medium text-white" : "hover:bg-sidebar-accent/60 opacity-85 hover:opacity-100",
                      )
                    }
                  >
                    <i.icon className="size-4 shrink-0" />
                    {!collapsed && <span className="truncate">{i.label}</span>}
                  </NavLink>
                ))}
              </div>
            );
          })}
        </nav>
        <button
          className="border-sidebar-border hover:bg-sidebar-accent/60 flex h-10 items-center gap-2 border-t px-4 text-xs opacity-70"
          onClick={() => setCollapsed((c) => !c)}
          title="Thu gọn (Ctrl+B)"
        >
          {collapsed ? <PanelLeftOpen className="size-4" /> : <PanelLeftClose className="size-4" />}
          {!collapsed && "Thu gọn"}
        </button>
      </aside>
      <div className="flex min-w-0 flex-1 flex-col">
        <header className="no-print bg-card flex h-14 shrink-0 items-center justify-between gap-3 border-b px-4">
          <div className="text-muted-foreground hidden text-xs md:block">
            Phím tắt: <Kbd>/</Kbd> tìm kiếm · <Kbd>Alt+N</Kbd> tạo mới · <Kbd>Ctrl+S</Kbd> lưu · <Kbd>Alt+1…8</Kbd> chuyển màn hình
          </div>
          <div className="ml-auto flex items-center gap-2">
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="ghost" size="icon" aria-label="Giao diện">
                  <ThemeIcon />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                <DropdownMenuItem onClick={() => setMode("light")}><Sun /> Sáng</DropdownMenuItem>
                <DropdownMenuItem onClick={() => setMode("dark")}><Moon /> Tối</DropdownMenuItem>
                <DropdownMenuItem onClick={() => setMode("system")}><Monitor /> Theo hệ thống</DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="ghost" className="h-9 gap-2 px-2">
                  <span className="bg-primary/15 text-primary grid size-7 place-items-center rounded-full text-xs font-semibold">
                    {user?.full_name?.[0]?.toUpperCase() ?? "?"}
                  </span>
                  <span className="hidden text-left leading-tight sm:block">
                    <span className="block text-sm">{user?.full_name}</span>
                    <span className="text-muted-foreground block text-[11px]">{user?.roles.map((r) => ROLE_NAMES[r] ?? r).join(", ")}</span>
                  </span>
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="w-52">
                <DropdownMenuLabel>{user?.username}</DropdownMenuLabel>
                <DropdownMenuSeparator />
                <DropdownMenuItem onClick={() => setPwOpen(true)}><KeyRound /> Đổi mật khẩu</DropdownMenuItem>
                <DropdownMenuItem onClick={() => logout()}><LogOut /> Đăng xuất</DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          </div>
        </header>
        <main className="min-h-0 flex-1 overflow-auto p-5">
          <Outlet />
        </main>
      </div>
      <ChangePasswordDialog open={pwOpen} onOpenChange={setPwOpen} />
    </div>
  );
}
