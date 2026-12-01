export type User = {
  id: string;
  username: string;
  full_name: string;
  must_change_password: boolean;
  roles: string[];
  permissions: string[];
};

export type Page<T> = { items: T[]; total: number; page: number; page_size: number };

// Rows come from PostgreSQL as JSON; numeric columns arrive as numbers.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type Row = Record<string, any>;

export type ListParams = {
  page?: number;
  page_size?: number;
  search?: string;
  sort?: string;
  dir?: "asc" | "desc";
  status?: string;
  category_id?: string;
  warehouse_id?: string;
  location_id?: string;
  product_id?: string;
  supplier_id?: string;
  stock_status?: string;
  date_from?: string;
  date_to?: string;
  txn_type?: string;
  [k: string]: unknown;
};
