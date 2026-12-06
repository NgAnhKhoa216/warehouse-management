// Labels, colours and small helpers shared by every screen (same wording as the customer's demo).

export const TYPES: Record<string, { label: string; tone: string }> = {
  NHAP_KHO_TONG: { label: "Nhập kho tổng", tone: "nhap" },
  XUAT_KHO_TONG_SANG_KHU: { label: "Xuất sang khu", tone: "nhap" },
  LUAN_CHUYEN: { label: "Luân chuyển", tone: "chuyen" },
  BAN_RA: { label: "Bán ra", tone: "ban" },
  TRA_VE_KHO_TONG: { label: "Trả về kho tổng", tone: "tra" },
  THAT_THOAT: { label: "Thất thoát", tone: "mat" },
  DIEU_CHINH: { label: "Điều chỉnh", tone: "chinh" },
  MUON_VAO: { label: "Mượn hàng", tone: "nhap" },
  TRA_MUON: { label: "Trả hàng mượn", tone: "tra" },
  CHO_MUON: { label: "Cho mượn", tone: "chuyen" },
  NHAN_TRA: { label: "Nhận trả", tone: "nhap" },
};
export const TYPE_ORDER = ["NHAP_KHO_TONG", "XUAT_KHO_TONG_SANG_KHU", "BAN_RA", "TRA_VE_KHO_TONG", "LUAN_CHUYEN", "THAT_THOAT", "DIEU_CHINH", "MUON_VAO", "TRA_MUON", "CHO_MUON", "NHAN_TRA"];

export const ROLES: Record<string, string> = {
  ADMIN: "Quản trị",
  THU_KHO: "Thủ kho tổng",
  QUAN_LY: "Quản lý",
  NHAN_VIEN: "Nhân viên ca",
};

/** Quantity, Vietnamese grouping, up to 3 decimals. */
export const fmt = (n: unknown) => (n == null ? "–" : Number(n).toLocaleString("vi-VN", { maximumFractionDigits: 3 }));
export const money = (n: unknown) => (n == null ? "" : `${Number(n).toLocaleString("vi-VN")} đ`);
/** Splits a VND amount evenly between n people in whole đồng; the first ones take the leftover đồng. */
export const splitMoney = (total: number, n: number) => {
  const base = Math.floor(total / n), extra = total - base * n;
  return Array.from({ length: n }, (_, i) => base + (i < extra ? 1 : 0));
};
export const time = (t: string) => new Date(t).toLocaleTimeString("vi-VN", { hour: "2-digit", minute: "2-digit" });
export const dateTime = (t?: string | null) => (t ? new Date(t).toLocaleString("vi-VN") : "");
export const day = (d: string) => new Date(d + "T00:00:00").toLocaleDateString("vi-VN");
export const weekday = (d: string) => new Date(d + "T00:00:00").toLocaleDateString("vi-VN", { weekday: "long", day: "2-digit", month: "2-digit", year: "numeric" });

/** Local business date as YYYY-MM-DD, `back` days ago. */
export const today = (back = 0) => new Date(Date.now() - back * 864e5).toLocaleDateString("sv-SE");

/** Lower-case without Vietnamese accents, so "nuoc suoi" finds "Nước suối". */
export const norm = (s = "") =>
  String(s).normalize("NFD").replace(/[̀-ͯ]/g, "").replace(/đ/g, "d").replace(/Đ/g, "D").toLowerCase();

export const round3 = (n: number) => Math.round(n * 1000) / 1000;

export const START_PAGE: Record<string, string> = { NHAN_VIEN: "ca", THU_KHO: "calam", QUAN_LY: "baocao", ADMIN: "baocao" };
