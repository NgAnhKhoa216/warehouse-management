import { Link, useNavigate, useParams } from "react-router-dom";
import { ArrowLeft, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { ConfirmButton, DataTable, PageHeader, Section, StatusBadge } from "@/components/common";
import { PrintButton } from "@/components/pickers";
import { Button } from "@/components/ui/button";
import { useFetch } from "@/hooks/useList";
import { call, errorMessage } from "@/lib/api";
import { date, dateTime, money, qty } from "@/lib/format";
import { REF_ROUTE, TXN_TYPE } from "@/lib/labels";
import { useCan } from "@/stores/auth";
import type { Row } from "@/types";

export function ProductDetailPage() {
  const { id } = useParams();
  const navigate = useNavigate();
  const canDelete = useCan("products.delete");
  const { data } = useFetch<{ product: Row; balances: Row[]; history: Row[] }>("products.get", { id }, [id]);
  const p = data?.product;
  if (!p) return null;
  const info: [string, React.ReactNode][] = [
    ["SKU", <span className="font-mono">{p.sku}</span>],
    ["Mã vạch", <span className="font-mono">{p.barcode}</span>],
    ["Danh mục", p.category_name],
    ["Đơn vị tính", p.uom],
    ["Giá vốn", money(p.cost_price)],
    ["Giá bán", money(p.selling_price)],
    ["Tồn tối thiểu / tối đa", `${qty(p.min_stock)} / ${p.max_stock != null ? qty(p.max_stock) : "—"}`],
    ["Vị trí mặc định", p.default_location_code ? `${p.default_warehouse_code}/${p.default_location_code}` : "—"],
    ["Quản lý lô / HSD", `${p.track_lots ? "Có" : "Không"} / ${p.track_expiry ? "Có" : "Không"}`],
    ["Tạo lúc", dateTime(p.created_at)],
    ["Cập nhật", dateTime(p.updated_at)],
  ];
  return (
    <div className="mx-auto max-w-[1400px]">
      <PageHeader
        title={p.name}
        subtitle={<span className="flex items-center gap-2">{p.sku} <StatusBadge status={p.status} /> <StatusBadge status={p.stock_status} /></span>}
        actions={
          <>
            <Button variant="outline" size="sm" onClick={() => navigate(-1)}><ArrowLeft /> Quay lại</Button>
            <PrintButton />
            {canDelete && (
              <ConfirmButton variant="outline" size="sm" destructive title={`Xoá sản phẩm ${p.sku}?`}
                description="Chỉ xoá được sản phẩm chưa phát sinh giao dịch. Với sản phẩm đã có lịch sử, hãy chuyển trạng thái sang Ngưng."
                confirmLabel="Xoá"
                onConfirm={async () => {
                  try { await call("products.delete", { id: p.id }); toast.success("Đã xoá sản phẩm"); navigate("/products"); } catch (e) { toast.error(errorMessage(e)); }
                }}>
                <Trash2 /> Xoá
              </ConfirmButton>
            )}
          </>
        }
      />
      <div className="grid gap-4 lg:grid-cols-3">
        <Section title="Thông tin">
          <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 text-sm">
            {info.map(([k, v]) => (
              <div key={k} className="contents">
                <dt className="text-muted-foreground">{k}</dt>
                <dd>{v}</dd>
              </div>
            ))}
          </dl>
          {p.description && <p className="text-muted-foreground mt-3 text-sm whitespace-pre-wrap">{p.description}</p>}
        </Section>
        <Section title={`Tồn kho: ${qty(p.on_hand)} ${p.uom} · ${money(p.stock_value)} ₫`} className="lg:col-span-2">
          <DataTable
            dense
            rows={data!.balances}
            rowKey="lot_id"
            empty="Chưa có tồn kho"
            columns={[
              { key: "warehouse_code", header: "Kho" },
              { key: "location_code", header: "Vị trí" },
              { key: "lot_number", header: "Lô", className: "font-mono text-xs" },
              { key: "expiry_date", header: "HSD", render: (r) => date(r.expiry_date) },
              { key: "quantity", header: "Số lượng", align: "right", render: (r) => qty(r.quantity) },
              { key: "unit_cost", header: "Đơn giá lô", align: "right", render: (r) => money(r.unit_cost) },
              { key: "value", header: "Giá trị", align: "right", render: (r) => money(r.quantity * r.unit_cost) },
            ]}
          />
        </Section>
      </div>
      <Section title="Lịch sử biến động (500 giao dịch gần nhất)" className="mt-4">
        <DataTable
          dense
          rows={data!.history}
          rowKey="seq"
          columns={[
            { key: "occurred_at", header: "Thời gian", render: (r) => dateTime(r.occurred_at) },
            { key: "txn_type", header: "Loại", render: (r) => TXN_TYPE[r.txn_type] ?? r.txn_type },
            { key: "reference_no", header: "Chứng từ", render: (r) => <Link className="text-primary font-mono text-xs hover:underline" to={`${REF_ROUTE[r.reference_type]}/${r.reference_id}`}>{r.reference_no}</Link> },
            { key: "warehouse_code", header: "Kho" },
            { key: "location_code", header: "Vị trí" },
            { key: "lot_number", header: "Lô", className: "font-mono text-xs" },
            { key: "quantity", header: "SL", align: "right", render: (r) => <span className={r.quantity < 0 ? "text-destructive" : "text-success"}>{r.quantity > 0 ? "+" : ""}{qty(r.quantity)}</span> },
            { key: "balance_after", header: "Tồn sau (dòng lô)", align: "right", render: (r) => qty(r.balance_after) },
            { key: "unit_cost", header: "Đơn giá", align: "right", render: (r) => money(r.unit_cost) },
            { key: "reason", header: "Lý do" },
            { key: "username", header: "Người dùng" },
          ]}
        />
      </Section>
    </div>
  );
}
