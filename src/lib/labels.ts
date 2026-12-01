export const DOC_STATUS: Record<string, { label: string; tone: "muted" | "info" | "success" | "warning" | "danger" }> = {
  DRAFT: { label: "Nháp", tone: "muted" },
  POSTED: { label: "Đã ghi sổ", tone: "success" },
  CANCELLED: { label: "Đã huỷ", tone: "danger" },
  IN_PROGRESS: { label: "Đang kiểm", tone: "info" },
  PENDING: { label: "Chờ duyệt", tone: "warning" },
  APPROVED: { label: "Đã duyệt", tone: "info" },
  PARTIALLY_RECEIVED: { label: "Nhận một phần", tone: "warning" },
  COMPLETED: { label: "Hoàn tất", tone: "success" },
  ACTIVE: { label: "Hoạt động", tone: "success" },
  INACTIVE: { label: "Ngưng", tone: "muted" },
  DISCONTINUED: { label: "Ngừng kinh doanh", tone: "danger" },
  OK: { label: "Đủ hàng", tone: "success" },
  LOW: { label: "Sắp hết", tone: "warning" },
  OUT: { label: "Hết hàng", tone: "danger" },
  OVER: { label: "Vượt tối đa", tone: "info" },
  EXPIRED: { label: "Đã hết hạn", tone: "danger" },
  EXPIRING: { label: "Sắp hết hạn", tone: "warning" },
  NO_EXPIRY: { label: "Không HSD", tone: "muted" },
};

export const TXN_TYPE: Record<string, string> = {
  RECEIPT: "Nhập kho",
  ISSUE: "Xuất kho",
  TRANSFER_OUT: "Chuyển đi",
  TRANSFER_IN: "Chuyển đến",
  ADJUSTMENT: "Điều chỉnh",
  COUNT: "Kiểm kê",
};

export const REF_ROUTE: Record<string, string> = {
  GOODS_RECEIPT: "/receipts",
  GOODS_ISSUE: "/issues",
  STOCK_TRANSFER: "/transfers",
  STOCK_ADJUSTMENT: "/adjustments",
};

export const ADJ_REASONS: Record<string, string> = {
  DAMAGED: "Hư hỏng",
  EXPIRED: "Hết hạn",
  LOST: "Mất mát",
  FOUND: "Phát hiện thừa",
  CORRECTION: "Điều chỉnh sai sót",
  OTHER: "Khác",
  COUNT: "Kiểm kê",
};

export const ROLE_NAMES: Record<string, string> = {
  ADMIN: "Quản trị viên",
  MANAGER: "Quản lý kho",
  STAFF: "Nhân viên kho",
  CONTROLLER: "Kiểm soát tồn kho",
  VIEWER: "Chỉ xem",
};
