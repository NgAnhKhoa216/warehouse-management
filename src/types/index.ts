export type User = {
  id: string;
  username: string;
  full_name: string;
  must_change_password: boolean;
  employee_id: number | null;
  role: string | null;
  roles: string[];
  permissions: string[];
};

// Rows come from PostgreSQL as JSON; numeric columns arrive as numbers.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type Row = Record<string, any>;

export type Product = { id: number; ma_hang: string; ten_hang: string; don_vi_tinh: string; dang_hoat_dong: boolean };
export type Location = { id: number; ten: string; loai: "KHO_TONG" | "KHU_LAU" | "CHI_NHANH"; cho_phep_ton_am: boolean; dang_hoat_dong: boolean };
export type Employee = { id: number; ma_nv: string; ten: string; dang_hoat_dong: boolean; username?: string | null; role?: string | null; khu_id?: number | null };
export type Line = { product_id: number; so_luong: number };
