import { useSearchParams } from "react-router-dom";
import { PageHeader } from "@/components/common";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { REPORTS, ReportView, movementColumns } from "../reports/ReportsPage";

const balance = REPORTS.find((r) => r.id === "balance")!;
const lots = REPORTS.find((r) => r.id === "lots")!;
const movements = { id: "inv-movements", label: "Thẻ kho", method: "inventory.movements", filters: ["date", "search", "warehouse", "category", "txn_type"] as const, columns: movementColumns };

export function InventoryPage() {
  const [sp, setSp] = useSearchParams();
  const tab = sp.get("tab") ?? "stock";
  return (
    <div>
      <PageHeader title="Tồn kho" subtitle="Tồn theo sản phẩm, kho, vị trí, lô; lịch sử biến động" />
      <Tabs value={tab} onValueChange={(t) => setSp({ tab: t })}>
        <TabsList className="no-print mb-3">
          <TabsTrigger value="stock">Số dư tồn kho</TabsTrigger>
          <TabsTrigger value="movements">Biến động (sổ kho)</TabsTrigger>
          <TabsTrigger value="lots">Lô & hạn sử dụng</TabsTrigger>
        </TabsList>
        <TabsContent value="stock"><ReportView def={balance} title="Báo cáo tồn kho" /></TabsContent>
        <TabsContent value="movements"><ReportView def={{ ...movements, filters: [...movements.filters] }} title="Sổ chi tiết vật tư hàng hoá" /></TabsContent>
        <TabsContent value="lots"><ReportView def={lots} /></TabsContent>
      </Tabs>
    </div>
  );
}
