import { useState } from "react";
import { KeyRound, Pencil, Plus } from "lucide-react";
import { toast } from "sonner";
import { DataTable, Field, PageHeader, Pagination, SearchInput, StatusBadge } from "@/components/common";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { useHotkey } from "@/hooks/useHotkey";
import { useFetch, useList } from "@/hooks/useList";
import { call, errorMessage } from "@/lib/api";
import { dateTime } from "@/lib/format";
import { ROLE_NAMES } from "@/lib/labels";
import type { Row } from "@/types";

type RolesData = { roles: Row[]; permissions: Row[] };

export function UsersPage() {
  const list = useList("users.list", { sort: "username" });
  const roles = useFetch<RolesData>("roles.list");
  const [editing, setEditing] = useState<Row | null>(null);
  const [resetting, setResetting] = useState<Row | null>(null);
  const [editRole, setEditRole] = useState<Row | null>(null);
  useHotkey("alt+n", () => setEditing({}));
  return (
    <div>
      <PageHeader title="Người dùng & phân quyền" actions={<Button size="sm" onClick={() => setEditing({})}><Plus /> Thêm người dùng</Button>} />
      <Tabs defaultValue="users">
        <TabsList className="mb-3">
          <TabsTrigger value="users">Người dùng</TabsTrigger>
          <TabsTrigger value="roles">Vai trò & quyền</TabsTrigger>
        </TabsList>
        <TabsContent value="users">
          <div className="mb-3"><SearchInput value={list.params.search ?? ""} onChange={(v) => list.set({ search: v })} /></div>
          <DataTable rows={list.data.items} loading={list.loading} params={list.params} onSort={(sort, dir) => list.set({ sort, dir })}
            columns={[
              { key: "username", header: "Tên đăng nhập", sort: "username", className: "font-medium" },
              { key: "full_name", header: "Họ tên", sort: "full_name" },
              { key: "email", header: "Email" },
              { key: "roles", header: "Vai trò", render: (r) => r.roles.map((c: string) => ROLE_NAMES[c] ?? c).join(", ") },
              { key: "last_login_at", header: "Đăng nhập gần nhất", sort: "last_login_at", render: (r) => dateTime(r.last_login_at) },
              { key: "is_active", header: "Trạng thái", render: (r) => <span className="flex gap-1"><StatusBadge status={r.is_active ? "ACTIVE" : "INACTIVE"} label={r.is_active ? "Hoạt động" : "Đã khoá"} />{r.must_change_password && <StatusBadge status="PENDING" label="Chờ đổi MK" />}</span> },
              { key: "_a", header: "", render: (r) => (
                <div className="flex justify-end gap-1">
                  <Button variant="ghost" size="icon" className="size-7" title="Đặt lại mật khẩu" onClick={() => setResetting(r)}><KeyRound className="size-3.5" /></Button>
                  <Button variant="ghost" size="icon" className="size-7" title="Sửa" onClick={() => setEditing(r)}><Pencil className="size-3.5" /></Button>
                </div>
              ) },
            ]} />
          <Pagination data={list.data} onPage={(page) => list.set({ page })} />
        </TabsContent>
        <TabsContent value="roles">
          <div className="mb-3 flex justify-end"><Button size="sm" variant="outline" onClick={() => setEditRole({ permissions: [] })}><Plus /> Thêm vai trò</Button></div>
          <DataTable rows={roles.data?.roles ?? []}
            columns={[
              { key: "code", header: "Mã", className: "font-mono text-xs" },
              { key: "name", header: "Tên vai trò", render: (r) => ROLE_NAMES[r.code] ?? r.name },
              { key: "description", header: "Mô tả" },
              { key: "permissions", header: "Số quyền", align: "right", render: (r) => r.permissions.length },
              { key: "user_count", header: "Người dùng", align: "right" },
              { key: "_e", header: "", render: (r) => r.code !== "ADMIN" && <Button variant="ghost" size="icon" className="size-7" onClick={() => setEditRole(r)}><Pencil className="size-3.5" /></Button> },
            ]} />
        </TabsContent>
      </Tabs>
      {editing && roles.data && <UserDialog user={editing} roles={roles.data.roles} onClose={(s) => { setEditing(null); if (s) { list.reload(); roles.reload(); } }} />}
      {resetting && <ResetDialog user={resetting} onClose={() => setResetting(null)} />}
      {editRole && roles.data && <RoleDialog role={editRole} permissions={roles.data.permissions} onClose={(s) => { setEditRole(null); if (s) roles.reload(); }} />}
    </div>
  );
}

function UserDialog({ user, roles, onClose }: { user: Row; roles: Row[]; onClose: (saved: boolean) => void }) {
  const [v, setV] = useState<Row>({ is_active: true, roles: [], ...user, password: "" });
  const toggle = (code: string) => setV({ ...v, roles: v.roles.includes(code) ? v.roles.filter((r: string) => r !== code) : [...v.roles, code] });
  const save = async () => {
    try {
      await call("users.save", { id: v.id, username: v.username, full_name: v.full_name, email: v.email || null, password: user.id ? undefined : v.password, roles: v.roles, is_active: v.is_active });
      toast.success("Đã lưu người dùng");
      onClose(true);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose(false)}>
      <DialogContent>
        <DialogHeader><DialogTitle>{user.id ? `Sửa ${user.username}` : "Thêm người dùng"}</DialogTitle></DialogHeader>
        <div className="grid grid-cols-2 gap-3">
          <Field label="Tên đăng nhập" required><Input autoFocus value={v.username ?? ""} onChange={(e) => setV({ ...v, username: e.target.value })} /></Field>
          <Field label="Họ tên" required><Input value={v.full_name ?? ""} onChange={(e) => setV({ ...v, full_name: e.target.value })} /></Field>
          <Field label="Email"><Input value={v.email ?? ""} onChange={(e) => setV({ ...v, email: e.target.value })} /></Field>
          {!user.id && <Field label="Mật khẩu tạm thời" required hint="Người dùng phải đổi khi đăng nhập lần đầu"><Input type="password" value={v.password} onChange={(e) => setV({ ...v, password: e.target.value })} /></Field>}
          <div className="col-span-2">
            <div className="mb-2 text-xs font-medium">Vai trò</div>
            <div className="grid grid-cols-2 gap-2">
              {roles.map((r) => (
                <label key={r.code} className="flex items-center gap-2 text-sm"><Checkbox checked={v.roles.includes(r.code)} onCheckedChange={() => toggle(r.code)} /> {ROLE_NAMES[r.code] ?? r.name}</label>
              ))}
            </div>
          </div>
          <label className="col-span-2 flex items-center gap-2 text-sm"><Checkbox checked={v.is_active} onCheckedChange={(c) => setV({ ...v, is_active: !!c })} /> Tài khoản hoạt động</label>
        </div>
        <DialogFooter><Button variant="outline" onClick={() => onClose(false)}>Huỷ</Button><Button onClick={save}>Lưu</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function ResetDialog({ user, onClose }: { user: Row; onClose: () => void }) {
  const [pw, setPw] = useState("");
  const save = async () => {
    try {
      await call("users.reset_password", { id: user.id, password: pw });
      toast.success(`Đã đặt lại mật khẩu cho ${user.username}. Người dùng phải đổi mật khẩu khi đăng nhập.`);
      onClose();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-sm">
        <DialogHeader><DialogTitle>Đặt lại mật khẩu: {user.username}</DialogTitle></DialogHeader>
        <Field label="Mật khẩu tạm thời" hint="Ít nhất 8 ký tự, có chữ và số"><Input type="password" autoFocus value={pw} onChange={(e) => setPw(e.target.value)} /></Field>
        <DialogFooter><Button variant="outline" onClick={onClose}>Huỷ</Button><Button onClick={save}>Đặt lại</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function RoleDialog({ role, permissions, onClose }: { role: Row; permissions: Row[]; onClose: (saved: boolean) => void }) {
  const [v, setV] = useState<Row>({ ...role, permissions: [...(role.permissions ?? [])] });
  const modules = [...new Set(permissions.map((p) => p.module))];
  const toggle = (code: string) => setV({ ...v, permissions: v.permissions.includes(code) ? v.permissions.filter((p: string) => p !== code) : [...v.permissions, code] });
  const save = async () => {
    try {
      await call("roles.save", { id: v.id, code: v.code ?? "", name: v.name ?? "", description: v.description, permissions: v.permissions });
      toast.success("Đã lưu vai trò");
      onClose(true);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose(false)}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader><DialogTitle>{role.id ? `Quyền của vai trò ${ROLE_NAMES[role.code] ?? role.name}` : "Thêm vai trò"}</DialogTitle></DialogHeader>
        <div className="grid grid-cols-3 gap-3">
          <Field label="Mã"><Input disabled={role.is_system} value={v.code ?? ""} onChange={(e) => setV({ ...v, code: e.target.value })} /></Field>
          <Field label="Tên" className="col-span-2"><Input value={v.name ?? ""} onChange={(e) => setV({ ...v, name: e.target.value })} /></Field>
        </div>
        <div className="grid max-h-96 grid-cols-2 gap-x-6 gap-y-3 overflow-auto rounded-md border p-3">
          {modules.map((m) => (
            <div key={m}>
              <div className="text-muted-foreground mb-1 text-xs font-semibold uppercase">{m}</div>
              {permissions.filter((p) => p.module === m).map((p) => (
                <label key={p.code} className="flex items-center gap-2 py-0.5 text-sm" title={p.code}>
                  <Checkbox checked={v.permissions.includes(p.code)} onCheckedChange={() => toggle(p.code)} /> {p.description}
                </label>
              ))}
            </div>
          ))}
        </div>
        <DialogFooter><Button variant="outline" onClick={() => onClose(false)}>Huỷ</Button><Button onClick={save}>Lưu</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function AuditPage() {
  const logs = useList("audit.list");
  const logins = useList("logins.list");
  return (
    <div>
      <PageHeader title="Nhật ký hệ thống" subtitle="Mọi thao tác thay đổi dữ liệu và lịch sử đăng nhập" />
      <Tabs defaultValue="audit">
        <TabsList className="mb-3"><TabsTrigger value="audit">Nhật ký thao tác</TabsTrigger><TabsTrigger value="logins">Lịch sử đăng nhập</TabsTrigger></TabsList>
        <TabsContent value="audit">
          <div className="mb-3"><SearchInput value={logs.params.search ?? ""} onChange={(v) => logs.set({ search: v })} placeholder="Tìm hành động, đối tượng, người dùng…" /></div>
          <DataTable dense rows={logs.data.items} loading={logs.loading} columns={[
            { key: "occurred_at", header: "Thời gian", render: (r) => dateTime(r.occurred_at) },
            { key: "username", header: "Người dùng" },
            { key: "action", header: "Hành động", className: "font-mono text-xs" },
            { key: "entity_type", header: "Đối tượng" },
            { key: "details", header: "Chi tiết", className: "max-w-xl truncate font-mono text-xs", render: (r) => JSON.stringify(r.details) },
          ]} />
          <Pagination data={logs.data} onPage={(page) => logs.set({ page })} />
        </TabsContent>
        <TabsContent value="logins">
          <div className="mb-3"><SearchInput value={logins.params.search ?? ""} onChange={(v) => logins.set({ search: v })} placeholder="Tìm tên đăng nhập…" /></div>
          <DataTable dense rows={logins.data.items} loading={logins.loading} columns={[
            { key: "occurred_at", header: "Thời gian", render: (r) => dateTime(r.occurred_at) },
            { key: "username", header: "Tên đăng nhập" },
            { key: "success", header: "Kết quả", render: (r) => <StatusBadge status={r.success ? "ACTIVE" : "CANCELLED"} label={r.success ? "Thành công" : "Thất bại"} /> },
            { key: "reason", header: "Lý do" },
          ]} />
          <Pagination data={logins.data} onPage={(page) => logins.set({ page })} />
        </TabsContent>
      </Tabs>
    </div>
  );
}
