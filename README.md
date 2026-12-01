# Quản Lý Kho — Warehouse Management (offline, Windows)

Phần mềm quản lý kho chạy offline trên Windows: **Tauri 2 + Rust** (backend), **React + TypeScript** (giao diện), **PostgreSQL cục bộ** (dữ liệu).

> English summary: offline desktop WMS. Rust core (`crates/wms-core`) holds all business rules and permission checks, the Tauri shell (`src-tauri`) exposes a single `rpc` command, the React UI (`src`) is in Vietnamese. Data lives in a local PostgreSQL 16 service installed by the Windows installer. See "Build" and "Limitations" below.

## Tính năng

| Module | Nội dung |
|---|---|
| Tổng quan | KPI, biểu đồ nhập/xuất 30 ngày, tồn theo nhóm, hàng luân chuyển nhiều, cảnh báo tồn thấp/hết/hết hạn |
| Sản phẩm | Thêm/sửa/xoá (chặn xoá khi đã có phát sinh), nhóm hàng, mã vạch (tìm/quét theo mã vạch hoặc SKU), nhập/xuất CSV & Excel (kiểm tra trước, all-or-nothing), in, lịch sử nhập xuất |
| Kho & vị trí | Nhiều kho, nhiều vị trí, vị trí mặc định |
| Tồn kho | Tồn theo sản phẩm/kho/vị trí/lô, lô & hạn dùng (xuất FEFO rồi FIFO), kiểm kê (chụp số liệu, nhập số đếm, tự tạo phiếu điều chỉnh chênh lệch), điều chỉnh có lý do, định giá tồn kho |
| Nhập / Xuất / Chuyển kho | Phiếu nháp → ghi sổ → huỷ (nháp). Ghi sổ là một giao dịch PostgreSQL, khoá theo sản phẩm (advisory lock + `FOR UPDATE`), chống ghi trùng (request_id) |
| Nhà cung cấp & Đơn mua | Trạng thái Nháp → Chờ duyệt → Đã duyệt → Nhận một phần → Hoàn tất / Đã huỷ, tạo phiếu nhập từ đơn mua, chặn nhận vượt số lượng |
| Báo cáo | Tồn kho, định giá, thẻ kho/nhật ký nhập xuất, chi tiết chứng từ, cảnh báo, lô & hạn dùng, kiểm tra toàn vẹn sổ kho; xuất CSV/Excel, in |
| Người dùng | Vai trò & quyền (28 quyền, 5 vai trò mẫu), mật khẩu Argon2id, khoá tài khoản khi sai nhiều lần, bắt đổi mật khẩu lần đầu, lịch sử đăng nhập, nhật ký thao tác |
| Hệ thống | Cài đặt công ty/kho, sao lưu (pg_dump) thủ công & tự động, kiểm tra file sao lưu, khôi phục (tự sao lưu an toàn trước), dữ liệu mẫu |

Phím tắt: `/` tìm kiếm, `Alt+N` tạo mới, `Ctrl+S` lưu, `Alt+1…8` chuyển trang, `Ctrl+B` thu gọn menu.

## Kiến trúc

```
crates/wms-core/    Rust: schema (migrations), nghiệp vụ, phân quyền, báo cáo, backup — test được không cần Tauri
  src/api.rs        Điểm vào RPC duy nhất: xác thực + kiểm tra quyền cho từng method
  src/inventory.rs  Bộ máy sổ kho: chỉ nơi này được thay đổi inventory_balances
  src/bin/cli.rs    wms-cli: migrate / health / backup / validate / integrity
src-tauri/          Vỏ desktop: kết nối DB, lệnh `rpc`, cài/sửa DB, sao lưu tự động
src/                React UI (tiếng Việt)
installer/          Script PowerShell cài PostgreSQL thành dịch vụ Windows + NSIS hooks
e2e/smoke.mjs       Test giao diện thật (Playwright) qua cầu RPC dev
```

Bảo mật: toàn bộ SQL dùng tham số (sqlx), mọi quyền kiểm tra trong Rust (UI chỉ ẩn/hiện nút), webview chỉ được gọi `rpc`, `shell_*` và hộp thoại mở/lưu file (`src-tauri/capabilities/default.json`), không có plugin fs/shell/http. Sổ kho (`inventory_transactions`) chỉ được thêm, trigger chặn sửa/xoá.

### Dữ liệu trên Windows

| Đường dẫn | Nội dung |
|---|---|
| `%ProgramFiles%\WarehouseManagement PostgreSQL\16` | PostgreSQL đi kèm |
| `%ProgramData%\WarehouseManagement\pgdata` | Dữ liệu (chỉ SYSTEM, Administrators, NetworkService) |
| `%ProgramData%\WarehouseManagement\config\database.json` | Thông tin kết nối của role `wms_app` (không phải superuser). Người dùng máy chỉ được đọc |
| `%ProgramData%\WarehouseManagement\config\postgres-superuser.txt` | Mật khẩu superuser `postgres` (chỉ Administrators) |
| `%ProgramData%\WarehouseManagement\backups` | Sao lưu tự động / an toàn |
| `%ProgramData%\WarehouseManagement\logs` | Nhật ký ứng dụng và cài đặt |

Dịch vụ `WMS-PostgreSQL` chạy tự động, chỉ nghe `localhost` (cổng trống đầu tiên từ 54329), xác thực SCRAM-SHA-256, tự khởi động lại khi lỗi. Dữ liệu nằm ngoài thư mục cài đặt nên **cập nhật / gỡ cài đặt không làm mất dữ liệu**; khi gỡ, trình gỡ hỏi có xoá dữ liệu không (mặc định: Không; gỡ im lặng `/S` không bao giờ xoá). Thư mục `backups` luôn được giữ.

## Phát triển

Yêu cầu: Rust stable, Node 22, PostgreSQL ≥ 15 (khuyến nghị 16) đang chạy.

```bash
npm install
# DB dev (role cần CREATEDB nếu chạy test)
export WMS_DATABASE_URL=postgres://wms_dev:matkhau@127.0.0.1:5432/wms_dev
npm run dev:web          # cầu RPC (127.0.0.1:8787) + Vite (http://localhost:1420), dùng trình duyệt
npm run tauri dev        # ứng dụng desktop (đọc WMS_DATABASE_URL)
```

Lần chạy đầu: màn hình "Thiết lập lần đầu" tạo tài khoản quản trị; vào **Hệ thống → Dữ liệu mẫu** để nạp dữ liệu thử.

### Test

```bash
DATABASE_URL=postgres://postgres:...@localhost/postgres cargo test -p wms-core   # 23 test, mỗi test 1 DB riêng
npm run typecheck && npm test                                                  # TypeScript + vitest
# E2E: chạy `npm run dev:web` với DB TRỐNG, rồi
npm run test:e2e
```

Các test backend gồm: ghi sổ đồng thời (10 phiếu xuất tranh nhau, đúng 6 thành công), chống ghi trùng, FEFO & giá vốn, bắt buộc lô/hạn dùng, tồn âm theo cài đặt + quyền, chuyển kho, đơn mua nhận một phần, kiểm kê, sổ kho chỉ thêm, khoá đăng nhập, phân quyền RPC, nhập/xuất file, sao lưu → khôi phục, chống SQL injection.

## Build bộ cài Windows

Phải build trên Windows (hoặc dùng GitHub Actions: `.github/workflows/ci.yml`, job `windows` tự làm các bước dưới, chạy thử cài im lặng và upload file `.exe`/`.msi`).

1. Cài Rust, Node 22, [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) (Windows 10/11 thường đã có).
2. Tải PostgreSQL 16 *binaries zip* cho Windows x64 (EDB, `postgresql-16.x-1-windows-x64-binaries.zip`), giải nén, xoá `pgAdmin 4`, `doc`, `include`, `StackBuilder`, `symbols`, rồi chép nội dung thư mục `pgsql` vào `src-tauri\resources\pgsql\` (phải có `bin\postgres.exe`).
3. `npm ci` rồi `npx tauri build`.
4. Kết quả: `target\release\bundle\nsis\*-setup.exe` (khuyến nghị) và `target\release\bundle\msi\*.msi`.

- **NSIS (.exe)**: sau khi chép file, tự chạy `setup-postgres.ps1` (cài/nâng cấp dịch vụ, tạo role & DB).
- **MSI**: không chạy hook; lần mở ứng dụng đầu tiên hiện nút **Cài đặt cơ sở dữ liệu** (hỏi quyền quản trị UAC) chạy cùng script. Gỡ MSI không gỡ dịch vụ PostgreSQL; chạy `uninstall-postgres.ps1` nếu cần.

### Dùng PostgreSQL có sẵn trên máy

```powershell
# PowerShell (Run as Administrator), trong thư mục cài đặt\scripts
.\setup-postgres.ps1 -UseExisting -Port 5432 -PgBin "C:\Program Files\PostgreSQL\16\bin" -SuperUser postgres
```
Script tạo role `wms_app` (NOSUPERUSER) + DB `wms` và ghi `database.json`; mật khẩu superuser chỉ dùng một lần, không lưu. Cần PostgreSQL ≥ 15.

## Vận hành & khắc phục sự cố

```powershell
$cfg = "$env:ProgramData\WarehouseManagement\config\database.json"
wms-cli health    --config $cfg          # kiểm tra kết nối, phiên bản, số migration
wms-cli migrate   --config $cfg
wms-cli backup    --config $cfg D:\sao-luu\kho.wmsbak
wms-cli validate  --config $cfg D:\sao-luu\kho.wmsbak
wms-cli integrity --config $cfg          # đối chiếu sổ kho với tồn
```
(`wms-cli.exe` được build cùng CI; hoặc `cargo build --release -p wms-core --bin wms-cli`.)

- **Không kết nối được DB**: `services.msc` → `WMS-PostgreSQL` → Start. Nếu không được, bấm **Sửa cài đặt cơ sở dữ liệu** trên màn hình lỗi (giữ nguyên dữ liệu). Nhật ký PostgreSQL: `pgdata\log`, nhật ký cài đặt: `logs\setup-postgres.log`.
- **Khôi phục**: trong ứng dụng, **Hệ thống → Sao lưu → Khôi phục** (gõ `RESTORE` để xác nhận). Ứng dụng tự tạo bản sao lưu an toàn trước, khôi phục trong một giao dịch, rồi chạy migration. Khôi phục thủ công:
  `pg_restore -h 127.0.0.1 -p <port> -U wms_app -d wms --clean --if-exists --single-transaction --no-owner file.wmsbak`
- **Chuyển máy**: sao lưu ở máy cũ → cài ứng dụng ở máy mới → thiết lập tài khoản tạm → khôi phục.

## Giới hạn hiện tại (chưa làm)

- **Bộ cài Windows chưa được chạy thử thật**: code được phát triển trên Linux. Phần Rust, giao diện và vỏ Tauri đã chạy và test trên Linux; script PowerShell, NSIS hooks và bộ cài chỉ được kiểm tra qua job CI Windows (cài im lặng, kiểm tra dịch vụ, health, backup, role không phải superuser). Cần thử lại trên máy Windows thật trước khi dùng.
- Chưa có **giữ hàng (reservation)**: cột `reserved_quantity` có sẵn và được trừ khi phân bổ, nhưng chưa có nghiệp vụ đặt giữ.
- **Mã vạch**: lưu, tìm và quét (máy quét dạng bàn phím) được; chưa in tem mã vạch dạng hình.
- Không ký số (code signing) bộ cài: Windows SmartScreen sẽ cảnh báo.
- Không có cập nhật tự động; cài bản mới đè lên bản cũ (dữ liệu giữ nguyên, migration tự chạy khi mở).
- Một máy một người dùng tại một thời điểm (ứng dụng desktop, không phải client/server nhiều máy).
