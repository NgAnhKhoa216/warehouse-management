import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { toast } from "sonner";
import { z } from "zod";
import { Field } from "@/components/common";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { call, errorMessage } from "@/lib/api";
import { useAuth } from "@/stores/auth";

const schema = z
  .object({
    current_password: z.string().min(1, "Nhập mật khẩu hiện tại"),
    new_password: z.string().min(8, "Ít nhất 8 ký tự").regex(/\d/, "Cần có chữ số").regex(/\p{L}/u, "Cần có chữ cái"),
    confirm: z.string(),
  })
  .refine((v) => v.new_password === v.confirm, { path: ["confirm"], message: "Mật khẩu xác nhận không khớp" });

function ChangePasswordForm({ onDone, forced }: { onDone: () => void; forced?: boolean }) {
  const refresh = useAuth((s) => s.refresh);
  const f = useForm<z.infer<typeof schema>>({ resolver: zodResolver(schema), defaultValues: { current_password: "", new_password: "", confirm: "" } });
  const e = f.formState.errors;
  const submit = f.handleSubmit(async (v) => {
    try {
      await call("auth.change_password", { current_password: v.current_password, new_password: v.new_password });
      toast.success("Đã đổi mật khẩu");
      await refresh();
      f.reset();
      onDone();
    } catch (err) {
      toast.error(errorMessage(err));
    }
  });
  return (
    <form onSubmit={submit} className="grid gap-3">
      <Field label={forced ? "Mật khẩu tạm thời" : "Mật khẩu hiện tại"} error={e.current_password?.message}><Input type="password" autoFocus {...f.register("current_password")} /></Field>
      <Field label="Mật khẩu mới" error={e.new_password?.message}><Input type="password" {...f.register("new_password")} /></Field>
      <Field label="Nhập lại mật khẩu mới" error={e.confirm?.message}><Input type="password" {...f.register("confirm")} /></Field>
      <div className="mt-2 flex justify-end">
        <Button type="submit" disabled={f.formState.isSubmitting}>Đổi mật khẩu</Button>
      </div>
    </form>
  );
}

export function ChangePasswordDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (o: boolean) => void }) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-sm">
        <DialogHeader>
          <DialogTitle>Đổi mật khẩu</DialogTitle>
        </DialogHeader>
        <ChangePasswordForm onDone={() => onOpenChange(false)} />
      </DialogContent>
    </Dialog>
  );
}

export function ForcedPasswordChange() {
  const logout = useAuth((s) => s.logout);
  return (
    <div className="bg-muted/40 grid min-h-full place-items-center p-6">
      <div className="bg-card w-full max-w-sm rounded-xl border p-7 shadow-sm">
        <div className="mb-4">
          <h1 className="text-lg font-semibold">Đặt mật khẩu mới</h1>
          <p className="text-muted-foreground text-sm">Tài khoản của bạn đang dùng mật khẩu tạm thời. Vui lòng đặt mật khẩu mới để tiếp tục.</p>
        </div>
        <ChangePasswordForm onDone={() => undefined} forced />
        <Button variant="link" className="mt-2 w-full" onClick={() => logout()}>Đăng xuất</Button>
      </div>
    </div>
  );
}
