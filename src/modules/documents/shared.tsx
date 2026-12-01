import { useState, type ReactNode } from "react";
import { useNavigate } from "react-router-dom";
import { ArrowLeft, Ban, CheckCircle2, Plus, Save, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { ConfirmButton, DataTable, NativeSelect, PageHeader, Pagination, SearchInput, StatusBadge, type Column } from "@/components/common";
import { ExportButton, PrintButton, WarehouseSelect } from "@/components/pickers";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useHotkey } from "@/hooks/useHotkey";
import { useList } from "@/hooks/useList";
import { call, errorMessage } from "@/lib/api";
import { date, dateTime, parseDecimal } from "@/lib/format";
import { cn } from "@/lib/utils";
import { useAuth, useCan } from "@/stores/auth";
import type { Row } from "@/types";

// ------------------------------------------------------------ list page
export function DocumentList({
  title, method, columns, newLabel, basePath, createPerm, statuses, fileName, extraFilters,
}: {
  title: string; method: string; columns: Column[]; newLabel?: string; basePath: string; createPerm?: string;
  statuses: string[]; fileName: string; extraFilters?: ReactNode;
}) {
  const navigate = useNavigate();
  const canCreate = useCan(createPerm ?? "__none__");
  const list = useList(method);
  useHotkey("alt+n", () => canCreate && navigate(`${basePath}/new`));
  return (
    <div>
      <PageHeader
        title={title}
        subtitle={`${list.data.total.toLocaleString("vi-VN")} chứng từ`}
        actions={
          <>
            <ExportButton method={method} params={list.params} columns={columns} fileName={fileName} />
            <PrintButton />
            {canCreate && newLabel && <Button size="sm" onClick={() => navigate(`${basePath}/new`)} title="Alt+N"><Plus /> {newLabel}</Button>}
          </>
        }
      />
      <div className="no-print mb-3 flex flex-wrap items-center gap-2">
        <SearchInput value={list.params.search ?? ""} onChange={(v) => list.set({ search: v })} placeholder="Tìm số chứng từ…  ( / )" />
        <NativeSelect className="w-44" value={list.params.status ?? ""} onChange={(e) => list.set({ status: e.target.value })} placeholder="Mọi trạng thái"
          options={statuses.map((s) => ({ value: s, label: (STATUS_VI[s] ?? s) }))} />
        <WarehouseSelect className="w-48" value={list.params.warehouse_id ?? ""} onChange={(v) => list.set({ warehouse_id: v })} placeholder="Mọi kho" activeOnly={false} />
        <Input type="date" className="w-40" value={list.params.date_from ?? ""} onChange={(e) => list.set({ date_from: e.target.value })} aria-label="Từ ngày" />
        <span className="text-muted-foreground">→</span>
        <Input type="date" className="w-40" value={list.params.date_to ?? ""} onChange={(e) => list.set({ date_to: e.target.value })} aria-label="Đến ngày" />
        {extraFilters}
      </div>
      <DataTable columns={columns} rows={list.data.items} loading={list.loading} params={list.params}
        onSort={(sort, dir) => list.set({ sort, dir })} onRowClick={(r) => navigate(`${basePath}/${r.id}`)} />
      <Pagination data={list.data} onPage={(page) => list.set({ page })} onPageSize={(page_size) => list.set({ page_size })} />
    </div>
  );
}

const STATUS_VI: Record<string, string> = {
  DRAFT: "Nháp", POSTED: "Đã ghi sổ", CANCELLED: "Đã huỷ", IN_PROGRESS: "Đang kiểm", PENDING: "Chờ duyệt",
  APPROVED: "Đã duyệt", PARTIALLY_RECEIVED: "Nhận một phần", COMPLETED: "Hoàn tất",
};

export const statusCol: Column = { key: "status", header: "Trạng thái", sort: "status", render: (r) => <StatusBadge status={r.status} /> };
export const dateCol = (key: string, header = "Ngày"): Column => ({ key, header, sort: key, render: (r) => date(r[key]) });
export const noCol = (key: string, header = "Số chứng từ"): Column => ({ key, header, sort: key, className: "font-mono text-xs font-medium" });

// ------------------------------------------------------------ editor helpers
export type Line = Row & { _key: string };
let keySeq = 0;
export const newKey = () => `l${++keySeq}`;

export function useLines(initial: Row[] = []) {
  const [lines, setLines] = useState<Line[]>(() => initial.map((l) => ({ ...l, _key: newKey() })));
  return {
    lines,
    reset: (rows: Row[]) => setLines(rows.map((l) => ({ ...l, _key: newKey() }))),
    add: (l: Row) => setLines((ls) => [...ls, { ...l, _key: newKey() }]),
    update: (key: string, patch: Row) => setLines((ls) => ls.map((l) => (l._key === key ? { ...l, ...patch } : l))),
    remove: (key: string) => setLines((ls) => ls.filter((l) => l._key !== key)),
  };
}

/** Numeric text input that accepts Vietnamese and English decimal formats. */
export function NumCell({ value, onChange, invalid, className, autoFocus }: { value: string; onChange: (v: string) => void; invalid?: boolean; className?: string; autoFocus?: boolean }) {
  const bad = invalid || (value.trim() !== "" && parseDecimal(value) === null);
  return (
    <Input inputMode="decimal" value={value} autoFocus={autoFocus} onChange={(e) => onChange(e.target.value)}
      className={cn("h-8 text-right tabular", bad && "border-destructive", className)} />
  );
}

/** Converts a user-entered string to a decimal string for the backend, or throws a readable error. */
export function decOrThrow(v: string | number | null | undefined, label: string, opts: { positive?: boolean; allowZero?: boolean; allowNegative?: boolean } = {}): string {
  const n = typeof v === "number" ? v : parseDecimal(String(v ?? ""));
  if (n === null || Number.isNaN(n)) throw new Error(`${label}: số không hợp lệ`);
  if (opts.positive && n <= 0) throw new Error(`${label}: phải lớn hơn 0`);
  if (!opts.allowNegative && !opts.positive && n < 0) throw new Error(`${label}: không được âm`);
  if (!opts.allowZero && n === 0 && !opts.positive) throw new Error(`${label}: không được bằng 0`);
  return String(n);
}

export function RemoveLine({ onClick }: { onClick: () => void }) {
  return (
    <Button type="button" variant="ghost" size="icon" className="text-muted-foreground hover:text-destructive size-7" onClick={onClick} aria-label="Xoá dòng">
      <Trash2 className="size-3.5" />
    </Button>
  );
}

/** Header + action bar for a document page. */
export function DocHeader({
  title, header, editable, backTo, onSave, onPost, onCancel, postPerm, createPerm, postLabel = "Xác nhận & ghi sổ", postDescription, extra,
}: {
  title: string; header: Row | null; editable: boolean; backTo: string;
  onSave?: () => Promise<void>; onPost?: () => Promise<void>; onCancel?: () => Promise<void>;
  postPerm: string; createPerm: string; postLabel?: string; postDescription?: ReactNode; extra?: ReactNode;
}) {
  const navigate = useNavigate();
  const can = useAuth((s) => s.can);
  const [saving, setSaving] = useState(false);
  const isDraft = !header || header.status === "DRAFT" || header.status === "IN_PROGRESS";
  const save = async () => {
    if (!onSave) return;
    setSaving(true);
    try {
      await onSave();
    } finally {
      setSaving(false);
    }
  };
  useHotkey("ctrl+s", save, editable && !!onSave);
  return (
    <PageHeader
      title={title}
      subtitle={
        header ? (
          <span className="flex flex-wrap items-center gap-2">
            <StatusBadge status={header.status} />
            {header.created_by_name && <span>Tạo bởi {header.created_by_name} · {dateTime(header.created_at)}</span>}
            {header.posted_at && <span>· Ghi sổ {dateTime(header.posted_at)} bởi {header.posted_by_name}</span>}
          </span>
        ) : "Chứng từ mới (nháp)"
      }
      actions={
        <>
          <Button variant="outline" size="sm" onClick={() => navigate(backTo)}><ArrowLeft /> Danh sách</Button>
          {extra}
          {header && <PrintButton />}
          {isDraft && header?.id && onCancel && can(createPerm) && (
            <ConfirmButton variant="outline" size="sm" destructive title="Huỷ chứng từ này?" description="Chứng từ nháp sẽ chuyển sang trạng thái Đã huỷ và không thể ghi sổ." confirmLabel="Huỷ chứng từ" onConfirm={onCancel}>
              <Ban /> Huỷ
            </ConfirmButton>
          )}
          {editable && onSave && can(createPerm) && (
            <Button size="sm" variant="outline" onClick={save} disabled={saving} title="Ctrl+S"><Save /> Lưu nháp</Button>
          )}
          {isDraft && header?.id && onPost && can(postPerm) && (
            <ConfirmButton size="sm" title={postLabel + "?"} description={postDescription ?? "Tồn kho sẽ được cập nhật ngay và không thể sửa chứng từ sau khi ghi sổ."} confirmLabel={postLabel} onConfirm={onPost}>
              <CheckCircle2 /> {postLabel}
            </ConfirmButton>
          )}
        </>
      }
    />
  );
}

/** Company block shown only on paper. */
export function PrintHeading({ title, no, dateText }: { title: string; no?: string; dateText?: string }) {
  const company = useAuth((s) => s.company);
  return (
    <div className="print-only mb-4">
      <div className="flex justify-between text-xs">
        <div>
          <div className="font-semibold">{company.name}</div>
          <div>{company.address}</div>
          <div>{company.phone}</div>
        </div>
        <div className="text-right">
          {no && <div>Số: <b>{no}</b></div>}
          {dateText && <div>Ngày: {dateText}</div>}
        </div>
      </div>
      <h1 className="mt-3 text-center text-lg font-bold uppercase">{title}</h1>
    </div>
  );
}

export function Signatures({ roles }: { roles: string[] }) {
  return (
    <div className="print-only mt-10">
      <div className="grid text-center text-xs" style={{ gridTemplateColumns: `repeat(${roles.length}, 1fr)` }}>
        {roles.map((r) => (
          <div key={r}><div className="font-semibold">{r}</div><div className="italic">(Ký, ghi rõ họ tên)</div><div className="h-16" /></div>
        ))}
      </div>
    </div>
  );
}

/** Wraps an async action with toast error handling. */
export async function run<T>(fn: () => Promise<T>, success?: string): Promise<T | undefined> {
  try {
    const r = await fn();
    if (success) toast.success(success);
    return r;
  } catch (e) {
    toast.error(e instanceof Error && !(e as { code?: string }).code ? e.message : errorMessage(e));
    return undefined;
  }
}

export const requestId = () => (crypto.randomUUID ? crypto.randomUUID() : undefined);

export { call };
