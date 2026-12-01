import { useEffect } from "react";
import { HashRouter, Navigate, Route, Routes } from "react-router-dom";
import { Loader2 } from "lucide-react";
import { Toaster } from "@/components/ui/sonner";
import { TooltipProvider } from "@/components/ui/tooltip";
import { AppLayout } from "@/layouts/AppLayout";
import { AdjustmentPage, AdjustmentsList } from "@/modules/inventory/Adjustments";
import { CountPage, CountsList } from "@/modules/inventory/Counts";
import { InventoryPage } from "@/modules/inventory/InventoryPage";
import { DashboardPage } from "@/modules/dashboard/DashboardPage";
import { IssuePage, IssuesList } from "@/modules/issues/Issues";
import { ProductDetailPage } from "@/modules/products/ProductDetailPage";
import { ProductsPage } from "@/modules/products/ProductsPage";
import { PurchaseOrderPage, PurchaseOrdersList } from "@/modules/purchase-orders/PurchaseOrders";
import { ReceiptPage, ReceiptsList } from "@/modules/receipts/Receipts";
import { ReportsPage } from "@/modules/reports/ReportsPage";
import { SuppliersPage } from "@/modules/suppliers/SuppliersPage";
import { SystemPage } from "@/modules/system/SystemPage";
import { TransferPage, TransfersList } from "@/modules/transfers/Transfers";
import { AuditPage, UsersPage } from "@/modules/users/UsersPage";
import { WarehousesPage } from "@/modules/warehouses/WarehousesPage";
import { ForcedPasswordChange } from "@/pages/auth/ChangePassword";
import { ConnectionErrorPage, LoginPage, SetupPage } from "@/pages/auth/Login";
import { useAuth } from "@/stores/auth";

function Guard({ perm, children }: { perm: string; children: React.ReactNode }) {
  const can = useAuth((s) => s.can(perm));
  return can ? <>{children}</> : <div className="text-muted-foreground p-10 text-center">Bạn không có quyền truy cập màn hình này.</div>;
}

export default function App() {
  const { loading, needsSetup, user, error, errorCode, refresh } = useAuth();
  useEffect(() => {
    refresh();
  }, [refresh]);

  let body: React.ReactNode;
  if (loading) body = <div className="grid h-full place-items-center"><Loader2 className="text-muted-foreground size-6 animate-spin" /></div>;
  else if (error && !user) body = <ConnectionErrorPage message={error} code={errorCode} onRetry={refresh} />;
  else if (needsSetup) body = <SetupPage />;
  else if (!user) body = <LoginPage />;
  else if (user.must_change_password) body = <ForcedPasswordChange />;
  else
    body = (
      <HashRouter>
        <Routes>
          <Route element={<AppLayout />}>
            <Route index element={<Guard perm="dashboard.view"><DashboardPage /></Guard>} />
            <Route path="products" element={<Guard perm="products.view"><ProductsPage /></Guard>} />
            <Route path="products/:id" element={<Guard perm="products.view"><ProductDetailPage /></Guard>} />
            <Route path="warehouses" element={<Guard perm="warehouses.view"><WarehousesPage /></Guard>} />
            <Route path="suppliers" element={<Guard perm="suppliers.view"><SuppliersPage /></Guard>} />
            <Route path="inventory" element={<Guard perm="inventory.view"><InventoryPage /></Guard>} />
            <Route path="receipts" element={<Guard perm="inventory.view"><ReceiptsList /></Guard>} />
            <Route path="receipts/:id" element={<Guard perm="inventory.view"><ReceiptPage /></Guard>} />
            <Route path="issues" element={<Guard perm="inventory.view"><IssuesList /></Guard>} />
            <Route path="issues/:id" element={<Guard perm="inventory.view"><IssuePage /></Guard>} />
            <Route path="transfers" element={<Guard perm="inventory.view"><TransfersList /></Guard>} />
            <Route path="transfers/:id" element={<Guard perm="inventory.view"><TransferPage /></Guard>} />
            <Route path="adjustments" element={<Guard perm="inventory.view"><AdjustmentsList /></Guard>} />
            <Route path="adjustments/:id" element={<Guard perm="inventory.view"><AdjustmentPage /></Guard>} />
            <Route path="counts" element={<Guard perm="inventory.view"><CountsList /></Guard>} />
            <Route path="counts/:id" element={<Guard perm="inventory.view"><CountPage /></Guard>} />
            <Route path="purchase-orders" element={<Guard perm="po.view"><PurchaseOrdersList /></Guard>} />
            <Route path="purchase-orders/:id" element={<Guard perm="po.view"><PurchaseOrderPage /></Guard>} />
            <Route path="reports" element={<Guard perm="reports.view"><ReportsPage /></Guard>} />
            <Route path="users" element={<Guard perm="users.manage"><UsersPage /></Guard>} />
            <Route path="audit" element={<Guard perm="audit.view"><AuditPage /></Guard>} />
            <Route path="system" element={<Guard perm="settings.manage"><SystemPage /></Guard>} />
            <Route path="*" element={<Navigate to="/" replace />} />
          </Route>
        </Routes>
      </HashRouter>
    );

  return (
    <TooltipProvider>
      {body}
      <Toaster position="bottom-right" />
    </TooltipProvider>
  );
}
