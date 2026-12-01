import { forwardRef, useState, type ReactNode } from "react";
import { ArrowDown, ArrowUp, ChevronLeft, ChevronRight, ChevronsUpDown, Loader2, Search } from "lucide-react";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { DOC_STATUS } from "@/lib/labels";
import { cn } from "@/lib/utils";
import type { ListParams, Page, Row } from "@/types";

export function PageHeader({ title, subtitle, actions }: { title: string; subtitle?: ReactNode; actions?: ReactNode }) {
  return (
    <div className="mb-4 flex flex-wrap items-start justify-between gap-3">
      <div>
        <h1 className="text-xl font-semibold tracking-tight">{title}</h1>
        {subtitle && <p className="text-muted-foreground mt-0.5 text-sm">{subtitle}</p>}
      </div>
      {actions && <div className="no-print flex flex-wrap items-center gap-2">{actions}</div>}
    </div>
  );
}

const TONES = {
  muted: "bg-muted text-muted-foreground border-transparent",
  info: "bg-primary/10 text-primary border-primary/20",
  success: "bg-success/12 text-success border-success/25",
  warning: "bg-warning/15 text-[color-mix(in_oklch,var(--warning),black_35%)] dark:text-warning border-warning/30",
  danger: "bg-destructive/10 text-destructive border-destructive/25",
};

export function StatusBadge({ status, label }: { status: string | null | undefined; label?: string }) {
  if (!status) return null;
  const s = DOC_STATUS[status] ?? { label: status, tone: "muted" as const };
  return (
    <span className={cn("inline-flex items-center rounded-md border px-1.5 py-0.5 text-xs font-medium whitespace-nowrap", TONES[s.tone])}>
      {label ?? s.label}
    </span>
  );
}

export function SearchInput({ value, onChange, placeholder, className }: { value: string; onChange: (v: string) => void; placeholder?: string; className?: string }) {
  return (
    <div className={cn("relative w-full sm:w-72", className)}>
      <Search className="text-muted-foreground absolute top-2.5 left-2.5 size-4" />
      <Input
        data-search
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder ?? "Tìm kiếm…  ( / )"}
        className="pl-8"
      />
    </div>
  );
}

type SelectProps = React.SelectHTMLAttributes<HTMLSelectElement> & { options: { value: string; label: string }[]; placeholder?: string };

/** Native select styled like shadcn inputs: fast, keyboard-friendly, works with react-hook-form. */
export const NativeSelect = forwardRef<HTMLSelectElement, SelectProps>(({ options, placeholder, className, ...rest }, ref) => (
  <select
    ref={ref}
    className={cn(
      "border-input bg-transparent dark:bg-input/30 h-9 w-full min-w-0 rounded-md border px-2.5 text-sm shadow-xs outline-none",
      "focus-visible:border-ring focus-visible:ring-ring/50 focus-visible:ring-[3px] disabled:opacity-50 [&>option]:bg-popover",
      className,
    )}
    {...rest}
  >
    {placeholder !== undefined && <option value="">{placeholder}</option>}
    {options.map((o) => (
      <option key={o.value} value={o.value}>
        {o.label}
      </option>
    ))}
  </select>
));
NativeSelect.displayName = "NativeSelect";

export function Field({ label, error, children, className, hint, required }: { label: string; error?: string; children: ReactNode; className?: string; hint?: string; required?: boolean }) {
  return (
    <div className={cn("grid gap-1.5", className)}>
      <Label className="text-xs font-medium">
        {label}
        {required && <span className="text-destructive">*</span>}
      </Label>
      {children}
      {error ? <p className="text-destructive text-xs">{error}</p> : hint ? <p className="text-muted-foreground text-xs">{hint}</p> : null}
    </div>
  );
}

export type Column<T = Row> = {
  key: string;
  header: string;
  sort?: string;
  align?: "right" | "center";
  className?: string;
  render?: (row: T, index: number) => ReactNode;
  /** include in CSV/Excel export (default true) */
  exportable?: boolean;
};

export function DataTable<T extends Row>({
  columns,
  rows,
  loading,
  params,
  onSort,
  onRowClick,
  empty,
  rowKey = "id",
  footer,
  dense,
}: {
  columns: Column<T>[];
  rows: T[];
  loading?: boolean;
  params?: ListParams;
  onSort?: (sort: string, dir: "asc" | "desc") => void;
  onRowClick?: (row: T) => void;
  empty?: string;
  rowKey?: string;
  footer?: ReactNode;
  dense?: boolean;
}) {
  return (
    <div className="bg-card print-area relative overflow-auto rounded-lg border">
      <table className="w-full caption-bottom text-sm">
        <thead className="bg-muted/50 sticky top-0 z-[1]">
          <tr className="border-b">
            {columns.map((c) => {
              const active = params?.sort === c.sort && c.sort;
              return (
                <th
                  key={c.key}
                  className={cn(
                    "text-muted-foreground h-9 px-3 text-left text-xs font-medium whitespace-nowrap",
                    c.align === "right" && "text-right",
                    c.align === "center" && "text-center",
                    c.className,
                  )}
                >
                  {c.sort && onSort ? (
                    <button
                      type="button"
                      className={cn("hover:text-foreground inline-flex items-center gap-1", c.align === "right" && "flex-row-reverse")}
                      onClick={() => onSort(c.sort!, active && params?.dir === "asc" ? "desc" : "asc")}
                    >
                      {c.header}
                      {active ? params?.dir === "desc" ? <ArrowDown className="size-3" /> : <ArrowUp className="size-3" /> : <ChevronsUpDown className="size-3 opacity-40" />}
                    </button>
                  ) : (
                    c.header
                  )}
                </th>
              );
            })}
          </tr>
        </thead>
        <tbody className={cn(loading && "opacity-60")}>
          {rows.map((r, i) => (
            <tr
              key={String(r[rowKey] ?? i) + i}
              className={cn("hover:bg-muted/40 border-b last:border-0", onRowClick && "cursor-pointer")}
              onClick={onRowClick ? () => onRowClick(r) : undefined}
              tabIndex={onRowClick ? 0 : undefined}
              onKeyDown={onRowClick ? (e) => e.key === "Enter" && onRowClick(r) : undefined}
            >
              {columns.map((c) => (
                <td
                  key={c.key}
                  className={cn(dense ? "px-3 py-1.5" : "px-3 py-2", "align-middle", c.align === "right" && "tabular text-right", c.align === "center" && "text-center", c.className)}
                >
                  {c.render ? c.render(r, i) : (r[c.key] as ReactNode)}
                </td>
              ))}
            </tr>
          ))}
          {!loading && rows.length === 0 && (
            <tr>
              <td colSpan={columns.length} className="text-muted-foreground py-10 text-center">
                {empty ?? "Không có dữ liệu"}
              </td>
            </tr>
          )}
        </tbody>
        {footer}
      </table>
      {loading && rows.length === 0 && (
        <div className="flex justify-center py-10">
          <Loader2 className="text-muted-foreground size-5 animate-spin" />
        </div>
      )}
    </div>
  );
}

export function Pagination({ data, onPage, onPageSize }: { data: Page<unknown>; onPage: (p: number) => void; onPageSize?: (n: number) => void }) {
  const pages = Math.max(1, Math.ceil(data.total / data.page_size));
  return (
    <div className="no-print text-muted-foreground mt-3 flex flex-wrap items-center justify-between gap-2 text-sm">
      <span>
        {data.total === 0 ? "0" : `${(data.page - 1) * data.page_size + 1}–${Math.min(data.page * data.page_size, data.total)}`} / {data.total.toLocaleString("vi-VN")} dòng
      </span>
      <div className="flex items-center gap-2">
        {onPageSize && (
          <NativeSelect
            className="h-8 w-24"
            value={String(data.page_size)}
            onChange={(e) => onPageSize(Number(e.target.value))}
            options={[25, 50, 100, 200].map((n) => ({ value: String(n), label: `${n}/trang` }))}
          />
        )}
        <Button variant="outline" size="icon" className="size-8" disabled={data.page <= 1} onClick={() => onPage(data.page - 1)} aria-label="Trang trước">
          <ChevronLeft />
        </Button>
        <span className="tabular min-w-16 text-center">
          {data.page}/{pages}
        </span>
        <Button variant="outline" size="icon" className="size-8" disabled={data.page >= pages} onClick={() => onPage(data.page + 1)} aria-label="Trang sau">
          <ChevronRight />
        </Button>
      </div>
    </div>
  );
}

/** Button that asks for confirmation before running `onConfirm`. */
export function ConfirmButton({
  children,
  title,
  description,
  confirmLabel = "Xác nhận",
  onConfirm,
  destructive,
  ...buttonProps
}: React.ComponentProps<typeof Button> & { title: string; description?: ReactNode; confirmLabel?: string; onConfirm: () => Promise<unknown> | void; destructive?: boolean }) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  return (
    <>
      <Button {...buttonProps} onClick={() => setOpen(true)}>
        {children}
      </Button>
      <AlertDialog open={open} onOpenChange={(o) => !busy && setOpen(o)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{title}</AlertDialogTitle>
            {description && <AlertDialogDescription asChild><div>{description}</div></AlertDialogDescription>}
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={busy}>Huỷ</AlertDialogCancel>
            <AlertDialogAction
              disabled={busy}
              className={destructive ? "bg-destructive hover:bg-destructive/90 text-white" : undefined}
              onClick={async (e) => {
                e.preventDefault();
                setBusy(true);
                try {
                  await onConfirm();
                  setOpen(false);
                } finally {
                  setBusy(false);
                }
              }}
            >
              {busy && <Loader2 className="animate-spin" />}
              {confirmLabel}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}

export function Stat({ label, value, icon, tone, hint }: { label: string; value: ReactNode; icon?: ReactNode; tone?: "default" | "warning" | "danger" | "success"; hint?: ReactNode }) {
  return (
    <div className="bg-card rounded-lg border p-4">
      <div className="text-muted-foreground flex items-center justify-between text-xs font-medium">
        {label}
        <span
          className={cn(
            "rounded-md p-1.5",
            tone === "warning" ? "bg-warning/15 text-warning" : tone === "danger" ? "bg-destructive/10 text-destructive" : tone === "success" ? "bg-success/12 text-success" : "bg-primary/10 text-primary",
          )}
        >
          {icon}
        </span>
      </div>
      <div className="tabular mt-2 text-2xl font-semibold tracking-tight">{value}</div>
      {hint && <div className="text-muted-foreground mt-1 text-xs">{hint}</div>}
    </div>
  );
}

export function Section({ title, actions, children, className }: { title?: ReactNode; actions?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <section className={cn("bg-card rounded-lg border", className)}>
      {(title || actions) && (
        <div className="flex items-center justify-between gap-2 border-b px-4 py-2.5">
          <h2 className="text-sm font-semibold">{title}</h2>
          {actions}
        </div>
      )}
      <div className="p-4">{children}</div>
    </section>
  );
}

export function Kbd({ children }: { children: ReactNode }) {
  return <kbd className="bg-muted text-muted-foreground rounded border px-1 py-0.5 font-mono text-[10px]">{children}</kbd>;
}
