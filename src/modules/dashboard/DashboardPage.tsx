import { Link } from "react-router-dom";
import { AlertTriangle, ArrowDownToLine, ArrowUpFromLine, Boxes, CircleDollarSign, FileClock, PackageX, Package, RefreshCw } from "lucide-react";
import { Bar, BarChart, CartesianGrid, Cell, Legend, Pie, PieChart, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import { DataTable, PageHeader, Section, Stat, StatusBadge } from "@/components/common";
import { Button } from "@/components/ui/button";
import { useFetch } from "@/hooks/useList";
import { date, dateTime, money, qty } from "@/lib/format";
import { REF_ROUTE, TXN_TYPE } from "@/lib/labels";
import type { Row } from "@/types";

type Dashboard = { kpi: Row; movement: Row[]; by_category: Row[]; top_moving: Row[]; recent: Row[]; alerts: Row[] };
const COLORS = ["var(--chart-1)", "var(--chart-2)", "var(--chart-3)", "var(--chart-4)", "var(--chart-5)", "var(--muted-foreground)"];
const tooltipStyle = { background: "var(--popover)", border: "1px solid var(--border)", borderRadius: 8, color: "var(--popover-foreground)", fontSize: 12 };

export function DashboardPage() {
  const { data, loading, reload } = useFetch<Dashboard>("dashboard.get");
  const k = data?.kpi ?? {};
  return (
    <div className="mx-auto max-w-[1500px]">
      <PageHeader
        title="Tổng quan kho"
        subtitle="Số liệu trực tiếp từ cơ sở dữ liệu"
        actions={<Button variant="outline" size="sm" onClick={reload} disabled={loading}><RefreshCw className={loading ? "animate-spin" : ""} /> Làm mới</Button>}
      />
      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Stat label="Tổng sản phẩm" value={qty(k.total_products)} icon={<Package className="size-4" />} hint={`${qty(k.open_purchase_orders)} đơn mua đang mở`} />
        <Stat label="Tổng số lượng tồn" value={qty(k.total_quantity)} icon={<Boxes className="size-4" />} />
        <Stat label="Giá trị tồn kho" value={`${money(k.total_value)} ₫`} icon={<CircleDollarSign className="size-4" />} tone="success" />
        <Stat label="Chứng từ nháp" value={qty(k.draft_documents)} icon={<FileClock className="size-4" />} hint="Chờ xác nhận" />
        <Stat label="Sắp hết hàng" value={qty(k.low_stock)} icon={<AlertTriangle className="size-4" />} tone="warning" />
        <Stat label="Hết hàng" value={qty(k.out_of_stock)} icon={<PackageX className="size-4" />} tone="danger" />
        <Stat label="Nhập hôm nay" value={qty(k.stock_in_today)} icon={<ArrowDownToLine className="size-4" />} tone="success" />
        <Stat label="Xuất hôm nay" value={qty(k.stock_out_today)} icon={<ArrowUpFromLine className="size-4" />} />
      </div>

      <div className="mt-4 grid gap-4 xl:grid-cols-3">
        <Section title="Biến động nhập – xuất 30 ngày" className="xl:col-span-2">
          <div className="h-64">
            <ResponsiveContainer>
              <BarChart data={data?.movement ?? []} margin={{ left: -10, right: 8, top: 4 }}>
                <CartesianGrid strokeDasharray="3 3" stroke="var(--border)" />
                <XAxis dataKey="day" tickFormatter={(v) => date(v).slice(0, 5)} fontSize={11} stroke="var(--muted-foreground)" />
                <YAxis fontSize={11} stroke="var(--muted-foreground)" />
                <Tooltip contentStyle={tooltipStyle} labelFormatter={(v) => date(String(v))} formatter={(v) => qty(v as number)} />
                <Legend wrapperStyle={{ fontSize: 12 }} />
                <Bar dataKey="stock_in" name="Nhập" fill="var(--chart-2)" radius={[3, 3, 0, 0]} isAnimationActive={false} />
                <Bar dataKey="stock_out" name="Xuất" fill="var(--chart-1)" radius={[3, 3, 0, 0]} isAnimationActive={false} />
              </BarChart>
            </ResponsiveContainer>
          </div>
        </Section>
        <Section title="Giá trị tồn theo danh mục">
          <div className="h-64">
            <ResponsiveContainer>
              <PieChart>
                <Pie data={data?.by_category ?? []} dataKey="value" nameKey="category" innerRadius={55} outerRadius={85} paddingAngle={2} isAnimationActive={false}>
                  {(data?.by_category ?? []).map((_, i) => <Cell key={i} fill={COLORS[i % COLORS.length]} />)}
                </Pie>
                <Tooltip contentStyle={tooltipStyle} formatter={(v) => `${money(v as number)} ₫`} />
                <Legend wrapperStyle={{ fontSize: 12 }} />
              </PieChart>
            </ResponsiveContainer>
          </div>
        </Section>
      </div>

      <div className="mt-4 grid gap-4 xl:grid-cols-3">
        <Section title="Sản phẩm xuất nhiều nhất (30 ngày)">
          <div className="h-64">
            <ResponsiveContainer>
              <BarChart data={data?.top_moving ?? []} layout="vertical" margin={{ left: 10, right: 10 }}>
                <CartesianGrid strokeDasharray="3 3" stroke="var(--border)" horizontal={false} />
                <XAxis type="number" fontSize={11} stroke="var(--muted-foreground)" />
                <YAxis type="category" dataKey="sku" width={70} fontSize={11} stroke="var(--muted-foreground)" />
                <Tooltip contentStyle={tooltipStyle} formatter={(v) => qty(v as number)} labelFormatter={(l) => (data?.top_moving ?? []).find((r) => r.sku === l)?.name ?? l} />
                <Bar dataKey="issued_quantity" name="Đã xuất" fill="var(--chart-1)" radius={[0, 4, 4, 0]} isAnimationActive={false} />
              </BarChart>
            </ResponsiveContainer>
          </div>
        </Section>
        <Section title="Cảnh báo tồn kho" className="xl:col-span-2" actions={<Link className="text-primary text-xs hover:underline" to="/reports?r=low">Xem báo cáo</Link>}>
          <div className="max-h-64 overflow-auto">
            <DataTable
              dense
              rows={data?.alerts ?? []}
              rowKey="sku"
              empty="Không có cảnh báo"
              columns={[
                { key: "kind", header: "Loại", render: (r) => <StatusBadge status={r.kind === "LOW_STOCK" ? "LOW" : r.kind === "OUT_OF_STOCK" ? "OUT" : r.kind} /> },
                { key: "sku", header: "SKU", render: (r) => <Link className="text-primary font-mono text-xs hover:underline" to={`/products/${r.product_id}`}>{r.sku}</Link> },
                { key: "name", header: "Sản phẩm" },
                { key: "lot_number", header: "Lô / HSD", render: (r) => (r.lot_number ? `${r.lot_number} · ${date(r.expiry_date)}` : "") },
                { key: "quantity", header: "Tồn", align: "right", render: (r) => qty(r.quantity) },
                { key: "min_stock", header: "Tối thiểu", align: "right", render: (r) => (r.kind.endsWith("STOCK") ? qty(r.min_stock) : "") },
              ]}
            />
          </div>
        </Section>
      </div>

      <Section title="Giao dịch gần đây" className="mt-4" actions={<Link className="text-primary text-xs hover:underline" to="/inventory?tab=movements">Xem tất cả</Link>}>
        <DataTable
          dense
          rows={data?.recent ?? []}
          rowKey="seq"
          columns={[
            { key: "occurred_at", header: "Thời gian", render: (r) => dateTime(r.occurred_at) },
            { key: "txn_type", header: "Loại", render: (r) => TXN_TYPE[r.txn_type] ?? r.txn_type },
            { key: "reference_no", header: "Chứng từ", render: (r) => <Link className="text-primary font-mono text-xs hover:underline" to={`${REF_ROUTE[r.reference_type]}/${r.reference_id}`}>{r.reference_no}</Link> },
            { key: "sku", header: "SKU", className: "font-mono text-xs" },
            { key: "product_name", header: "Sản phẩm" },
            { key: "warehouse_code", header: "Kho" },
            { key: "quantity", header: "Số lượng", align: "right", render: (r) => <span className={r.quantity < 0 ? "text-destructive" : "text-success"}>{r.quantity > 0 ? "+" : ""}{qty(r.quantity)}</span> },
            { key: "username", header: "Người thực hiện" },
          ]}
        />
      </Section>
    </div>
  );
}
