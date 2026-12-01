// Single RPC bridge. In the desktop app it calls the Rust `rpc` Tauri command;
// in browser dev mode (npm run dev:web) it posts to the dev server through Vite's proxy.
import { invoke } from "@tauri-apps/api/core";

export class ApiError extends Error {
  code: string;
  constructor(code: string, message: string) {
    super(message);
    this.code = code;
  }
}

export const isTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

let onUnauthorized: (() => void) | null = null;
export function setUnauthorizedHandler(fn: () => void) {
  onUnauthorized = fn;
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export async function call<T = any>(method: string, params: Record<string, unknown> = {}): Promise<T> {
  try {
    if (isTauri()) {
      return await invoke<T>("rpc", { method, params });
    }
    const res = await fetch("/rpc", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ method, params }),
    });
    const body = await res.json().catch(() => ({ code: "INTERNAL", message: res.statusText }));
    if (!res.ok) throw body;
    return body as T;
  } catch (e: unknown) {
    const err = toApiError(e);
    if (err.code === "UNAUTHORIZED" && onUnauthorized) onUnauthorized();
    throw err;
  }
}

function toApiError(e: unknown): ApiError {
  if (e instanceof ApiError) return e;
  if (e && typeof e === "object" && "code" in e && "message" in e) {
    const o = e as { code: string; message: string };
    return new ApiError(o.code, o.message);
  }
  if (e instanceof TypeError) return new ApiError("NETWORK", "Không kết nối được tới dịch vụ ứng dụng");
  return new ApiError("INTERNAL", String(e));
}

export function errorMessage(e: unknown): string {
  return translateError(toApiError(e));
}

/** Translates the stable error codes / common backend messages to Vietnamese. */
export function translateError(e: ApiError): string {
  const m = e.message;
  switch (e.code) {
    case "UNAUTHORIZED":
      return "Phiên đăng nhập đã hết. Vui lòng đăng nhập lại.";
    case "FORBIDDEN":
      return m.includes("change your password") ? "Bạn cần đổi mật khẩu trước." : `Bạn không có quyền thực hiện thao tác này (${m.split(": ").pop()}).`;
    case "INSUFFICIENT_STOCK":
      return m.replace("Not enough stock for", "Không đủ tồn kho cho").replace("requested", "yêu cầu").replace("available", "còn");
    case "NOT_CONFIGURED":
      return "Cơ sở dữ liệu chưa được cài đặt trên máy này.";
    case "SETUP_FAILED":
      return `Cài đặt cơ sở dữ liệu thất bại: ${m}`;
    case "DATABASE":
      return m.includes("Cannot reach") || m.includes("Cannot connect")
        ? "Không kết nối được PostgreSQL. Kiểm tra dịch vụ 'WMS-PostgreSQL' trong Services (services.msc)."
        : `Lỗi cơ sở dữ liệu: ${m}`;
    case "CONFLICT":
      if (m.startsWith("Duplicate value")) return `Giá trị đã tồn tại (${m.match(/\((.*)\)/)?.[1] ?? ""}). Vui lòng dùng mã khác.`;
      if (m.includes("referenced by other data")) return "Dữ liệu đang được sử dụng ở nơi khác nên không thể xoá/sửa.";
      return m;
    default:
      return VI[m] ?? m;
  }
}

const VI: Record<string, string> = {
  "Invalid username or password": "Sai tên đăng nhập hoặc mật khẩu",
  "This account is deactivated": "Tài khoản đã bị khoá",
  "Add at least one line": "Cần ít nhất một dòng hàng",
  "Current password is incorrect": "Mật khẩu hiện tại không đúng",
  "Password must be at least 8 characters": "Mật khẩu phải có ít nhất 8 ký tự",
  "Password must contain letters and digits": "Mật khẩu phải có cả chữ và số",
  "Explain the adjustment in the notes": "Vui lòng ghi rõ lý do điều chỉnh trong phần ghi chú",
  "Type RESTORE to confirm": "Gõ RESTORE để xác nhận",
};
