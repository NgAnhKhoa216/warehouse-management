# Quản Lý Kho — Warehouse Management (offline, Windows)

Phần mềm quản lý kho chạy offline trên Windows: **Tauri 2 + Rust** (backend), **React + TypeScript** (giao diện), **PostgreSQL cục bộ** (dữ liệu).

> English summary: offline desktop WMS. Rust core (`crates/wms-core`) holds all business rules and permission checks, the Tauri shell (`src-tauri`) exposes a single `rpc` command, the React UI (`src`) is in Vietnamese. Data lives in a local PostgreSQL 16 service installed by the Windows installer. See "Build" and "Limitations" below.

## Tính năng (v0.6 — theo bản demo "Kho chi nhánh" của khách hàng)

Mô hình: **một kho tổng** (có quầy bán tại sảnh) cấp hàng cho **nhiều khu/lầu bán hàng**. **Ca làm việc là ca của kho**: Quản trị hoặc Thủ kho bấm **Mở ca** đầu ngày và **Kết ca** sau khi đã kiểm kê và nhận lại hàng các khu; mọi phiếu ghi trong lúc ca mở thuộc ca đó và bị khoá khi kết ca. **Nhân viên khu không cần ca**: quản lý phân nhân viên cho khu (xoay theo ngày/tuần), nhân viên nhận hàng, bán, chuyển khu, trả về kho tại khu được phân. Mọi biến động kho là một **phiếu** ghi một lần, không sửa/xoá; sai sót được sửa bằng phiếu điều chỉnh.

| Màn hình | Vai trò thấy (mặc định) | Nội dung |
|---|---|---|
| Ca làm việc | Thủ kho, Quản lý, Quản trị | Mở ca / Kết ca của kho (ngày, giờ, người mở/kết); khi kết ca báo các khu còn hàng chưa nhận về; lịch sử ca 14 ngày |
| Khu của tôi | Nhân viên ca | Khu được phân; ô thao tác màu: Bán hàng, Nhận thêm, Chuyển khu, Trả về kho; tồn tại khu và tóm tắt trong ngày; **cảnh báo đỏ khi khu bị phạt** chưa đóng |
| Kho tổng | Thủ kho, Quản lý, Quản trị | Nhập từ NCC, Xuất sang khu, Bán tại sảnh, Tồn kho tổng, **Khu đền hàng** (gộp theo khu, kèm nhân viên khu hôm đó; vẫn có thể ghi đền cho một nhân viên; nhập số tiền, đánh dấu đã đóng) |
| Theo khu / Luân chuyển | Thủ kho, Quản lý, Quản trị | **Phân nhân viên phụ trách khu** (có hiệu lực ngay); thao tác thay cho khu (bán, nhận, chuyển, trả), chuyển hàng giữa các khu |
| Mượn – trả | Thủ kho, Quản lý, Quản trị | Mượn hàng / Trả hàng mượn / Cho mượn / Nhận trả với **chi nhánh khác**; tab **Công nợ hàng** cho biết từng chi nhánh còn nợ mình hay mình còn nợ họ bao nhiêu |
| Kiểm kê | Thủ kho, Quản lý, Quản trị | **Kiểm kê cuối ngày theo khu**, hai cách: *Đếm & nhận hết hàng về kho* (dòng không đếm tính là đủ; thiếu → **Thất thoát** + khu đền; thừa → Điều chỉnh; tồn âm → Điều chỉnh bù về 0; hàng đếm được → **Trả về kho tổng**) hoặc *Chỉ kiểm kê* (chỉ dòng đã đếm được ghi, hàng để tại khu). Kho tổng: chọn nhân viên chịu phần thiếu |
| Điều chỉnh | Quản lý, Quản trị | Giảm tồn / Tăng tồn / Ghi thất thoát, bắt buộc có lý do |
| Báo cáo | Thủ kho, Quản lý, Quản trị | Tồn hiện tại (ma trận sản phẩm × vị trí), Nhập–xuất–bán theo ngày, Thất thoát (theo khu/nhân viên/ngày), Đối chiếu: Tồn đầu + Nhập − Xuất − Bán − Trả ± Luân chuyển ± Mượn/trả − Thất thoát ± Điều chỉnh = Tồn lý thuyết, so với số kiểm kê |
| Lịch sử | Tất cả | Phiếu theo ngày và loại; nhân viên khu chỉ thấy phiếu của mình |
| Danh mục | Quản lý (xem), Quản trị (sửa, xoá) | Sản phẩm, Kho & khu/lầu (cho phép tồn âm), Chi nhánh khác, Nhân viên + tài khoản đăng nhập + vai trò. **Xoá** được khi chưa có phiếu/ca/đền hàng liên quan; đã có thì dùng Ngưng |
| Hệ thống | Quản trị | Sao lưu thủ công/tự động, khôi phục, kiểm tra kết nối & toàn vẹn, nạp dữ liệu mẫu, nhật ký thao tác & đăng nhập, **Phân quyền** (tick quyền cho Quản lý, Thủ kho, Nhân viên ca) |

Loại phiếu và số phiếu: Nhập kho tổng `PN`, Xuất sang khu `PX`, Luân chuyển `LC`, Bán ra `PB`, Trả về kho tổng `PR`, Thất thoát `PT`, Điều chỉnh `DC`, Mượn vào `MV`, Trả hàng mượn `TM`, Cho mượn `CM`, Nhận trả `NT` (dạng `PB-20261201-000001`). Bán và luân chuyển được phép vượt tồn (tồn khu âm, sẽ bù khi kiểm kê cuối ngày), các loại khác chặn vượt tồn trừ khi vị trí "cho phép tồn âm".

Quy tắc kiểm tra trong Rust (không chỉ ở giao diện): quyền của từng vai trò đọc từ cơ sở dữ liệu ở mỗi thao tác (đổi trong Phân quyền là có hiệu lực ngay); quyền Hệ thống và vai trò Quản trị chỉ Quản trị cấp được, người được quyền sửa danh mục không tạo/sửa được tài khoản Quản trị; nhân viên khu chỉ thao tác trên khu được phân; chỉ một ca kho mở tại một thời điểm, ca chưa kết phải kết trước khi mở ca mới; phiếu của ca đã kết bị khoá; chi nhánh khác chỉ dùng được trong phiếu mượn/trả; phiếu ghi trong một giao dịch PostgreSQL với khoá dòng tồn (`FOR UPDATE`) nên ghi đồng thời không bao giờ xuất quá tồn; `request_id` chống ghi trùng khi bấm hai lần.

Giao diện dùng lại đúng bộ CSS của bản demo (menu tối, phiếu vàng "Phiếu đang lập", bàn phím số, ô sản phẩm tìm không dấu), co giãn từ màn hình điện thoại đến máy tính.

**Khác với bản demo (cố ý):** không có nút "đăng nhập nhanh" bằng tài khoản mẫu và không có "Đặt lại dữ liệu mẫu" (không an toàn cho dữ liệu thật). Lần đầu chạy phải tạo tài khoản quản trị. Dữ liệu mẫu nạp từ **Hệ thống → Dữ liệu → Nạp dữ liệu mẫu** (chỉ khi chưa có sản phẩm/nhân viên): tạo các tài khoản `nv01`, `nv02`, `nv03`, `thukho`, `quanly` với mật khẩu tạm `kho12345`, **bắt buộc đổi ở lần đăng nhập đầu**.

**Phạt nhập hàng không báo (v0.6):** khi trả về kho tổng, nhân viên chọn được cả món đang “Hết” tại khu (quên báo nhập). Phiếu hiện cảnh báo đỏ; khi bấm trả, phần trả vượt tồn được tự lập **phiếu Xuất sang khu bổ sung** (ghi chú “Nhập không báo”), rồi mới ghi phiếu trả, và **khu** (không phải cá nhân) bị ghi một khoản **phạt cho mỗi lần trả** như vậy vào Khu đền hàng (nhãn “Phạt”). Theo khu và Khu của tôi hiện khung đỏ và đánh dấu ⚠ khu bị phạt cho tới khi tick “Đã đóng tiền”. **Mức phạt chỉnh được** ở đầu tab Khu đền hàng (mặc định 10.000 đ/lần, 0 = không phạt; người có quyền Khu đền hàng mới sửa được), áp dụng cho các lần trả sau khi đổi.

**Khôi phục bản sao lưu cũ (v0.6):** file `.wmsbak` của bất kỳ phiên bản nào khôi phục được vào bản mới: ứng dụng xoá toàn bộ bảng của ứng dụng rồi nạp file trong **một giao dịch** (lỗi giữa chừng thì không đổi gì), sau đó chạy migration để nâng dữ liệu cũ lên cấu trúc hiện tại (số liệu tồn, ca, phân khu, đền hàng tự đồng bộ như khi nâng cấp bình thường).

**Chia tiền đền theo nhân viên (v0.6.2):** mỗi khoản đền/phạt của khu lưu lại các nhân viên đang được phân vào khu lúc ghi khoản đó; Khu đền hàng hiện tên từng người và số tiền chia đều (ví dụ khu đền 300.000 đ, 3 người trực → mỗi người 100.000 đ; tiền lẻ đồng dồn cho người đầu). Khoản ghi lúc khu chưa có ai được phân hiện “chưa chia”. Khoản đền có từ trước v0.6.2 được gán cho nhân viên đang phân khu lúc nâng cấp.

**Thông báo nhóm (v0.6.3):** Khu đền hàng → **Tạo thông báo nhóm** soạn sẵn tin (từng khu, từng người, tiền phạt, tổng cần đóng) để sao chép và dán vào nhóm Messenger/Zalo. Ứng dụng không tự gửi: Messenger không cho bot gửi vào nhóm chat.

**Kết ca đặt lại mọi thứ (v0.6.2)** trừ tồn kho tổng và tiền đền/phạt chưa đóng: hàng còn ở các khu tự trả về kho tổng theo số trên máy (tồn âm điều chỉnh về 0, không ghi thất thoát; muốn ghi thiếu thì Kiểm kê trước), và mọi nhân viên bị bỏ phân khu, ca sau phân lại trong Theo khu.

**Nâng cấp từ v0.5:** dữ liệu được giữ nguyên; thêm cột đánh dấu khoản phạt trong đền hàng.

**Nâng cấp từ v0.4:** dữ liệu được giữ nguyên. Các ca theo khu cũ còn mở được đóng lại (hàng vẫn ở khu); từ đây Quản trị/Thủ kho mở ca kho bằng tay. Quản trị có thêm quyền "Xoá danh mục"; các vai trò khác giữ quyền như cũ cho tới khi bạn chỉnh trong Phân quyền.

**Nâng cấp từ v0.3:** dữ liệu được giữ nguyên; mỗi nhân viên được phân sẵn vào khu của ca gần nhất của họ. Nhật ký thao tác không còn hiện cột Chi tiết (dữ liệu vẫn được lưu).

**Nâng cấp từ v0.2:** dữ liệu được giữ nguyên. Ca cũ chuyển sang dạng nhiều nhân viên; các khoản đền hàng cũ phát sinh từ thất thoát tại khu được chuyển sang cho khu đó.

**Nâng cấp từ v0.1:** khi mở v0.2 lần đầu, migration chuyển cơ sở dữ liệu sang mô hình mới và **xoá dữ liệu nghiệp vụ cũ** (sản phẩm, kho, lô, phiếu nhập/xuất, đơn mua, nhà cung cấp). Tài khoản người dùng, nhật ký, cài đặt và sao lưu được giữ; vai trò cũ được đổi: Quản lý/Kiểm soát/Xem → Quản lý, Nhân viên → Nhân viên ca. Nếu cần giữ dữ liệu v0.1, hãy sao lưu trước khi cài v0.2.

## Kiến trúc

```
crates/wms-core/    Rust: schema (migrations), nghiệp vụ, phân quyền, báo cáo, backup — test được không cần Tauri
  src/api.rs        Điểm vào RPC duy nhất: xác thực + kiểm tra quyền cho từng method
  src/kho.rs        Nghiệp vụ: ghi phiếu (nơi duy nhất thay đổi stock_balances), ca, kết ca, kiểm kê, đền hàng, báo cáo
  src/catalog.rs    Danh mục sản phẩm, vị trí, nhân viên + tài khoản
  src/bin/cli.rs    wms-cli: migrate / health / backup / validate / integrity
src-tauri/          Vỏ desktop: kết nối DB, lệnh `rpc`, cài/sửa DB, sao lưu tự động
src/                React UI (tiếng Việt)
installer/          Script PowerShell cài PostgreSQL thành dịch vụ Windows + NSIS hooks
e2e/smoke.mjs       Test giao diện thật (Playwright) qua cầu RPC dev
```

Bảo mật: toàn bộ SQL dùng tham số (sqlx), mọi quyền kiểm tra trong Rust (UI chỉ ẩn/hiện nút), webview chỉ được gọi `rpc`, `shell_*` và hộp thoại mở/lưu file (`src-tauri/capabilities/default.json`), không có plugin fs/shell/http. Phiếu (`vouchers`, `voucher_lines`) chỉ được thêm, trigger chặn sửa/xoá.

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

Lần chạy đầu: màn hình "Thiết lập lần đầu" tạo tài khoản quản trị; vào **Hệ thống → Dữ liệu → Nạp dữ liệu mẫu** để nạp dữ liệu thử.

### Test

```bash
DATABASE_URL=postgres://postgres:...@localhost/postgres cargo test -p wms-core   # test tích hợp, mỗi test 1 DB riêng
npm run typecheck && npm test                                                  # TypeScript + vitest
# E2E: chạy `npm run dev:web` với DB TRỐNG, rồi
npm run test:e2e
```

Các test backend (`crates/wms-core/tests/kho.rs`) gồm: ghi phiếu và kiểm tra vị trí/loại phiếu, nhân viên khu chỉ thao tác trên khu được phân, Quản trị/Thủ kho mở – kết ca kho và khoá phiếu của ca, đếm & nhận hàng khu về kho (thất thoát + khu đền hàng + điều chỉnh bù âm + trả về kho), xoay nhân viên giữa các khu, mượn – trả với chi nhánh khác và công nợ hàng, kiểm kê thiếu/thừa, xoá danh mục chưa dùng (đã dùng thì từ chối), phân quyền cho Quản lý và chặn leo thang lên Quản trị, 12 phiếu xuất đồng thời không bao giờ vượt tồn, chống ghi trùng, tài khoản/vai trò/khoá đăng nhập, dữ liệu mẫu khớp demo, sao lưu → khôi phục; sau mỗi test đối chiếu toàn bộ phiếu với tồn. Test E2E (`e2e/smoke.mjs`) chạy giao diện thật: thiết lập, dữ liệu mẫu, báo cáo, nhân viên khu nhận/bán, thủ kho nhập/xuất + đếm & nhận hàng khu + kết ca/mở ca + đền hàng, quản trị xoá danh mục, phân quyền cho Quản lý (Quản lý đăng nhập thấy quyền mới), phân nhân viên cho khu, kiểm kê cuối ngày theo khu, mượn – trả, điều chỉnh/sao lưu/nhật ký, giao diện điện thoại.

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
- **Khôi phục**: trong ứng dụng, **Hệ thống → Sao lưu → Khôi phục** (gõ `RESTORE` để xác nhận). Ứng dụng tự tạo bản sao lưu an toàn trước, xoá các bảng của ứng dụng và nạp file trong một giao dịch, rồi chạy migration; file của phiên bản cũ hơn cũng khôi phục được. Nên khôi phục trong ứng dụng; `pg_restore --clean` thủ công không khôi phục được file cũ vào cơ sở dữ liệu đã nâng cấp.
- **Chuyển máy**: sao lưu ở máy cũ → cài ứng dụng ở máy mới → thiết lập tài khoản tạm → khôi phục.

## Giới hạn hiện tại (chưa làm)

- **Bộ cài Windows chưa được chạy thử thật**: code được phát triển trên Linux. Phần Rust, giao diện và vỏ Tauri đã chạy và test trên Linux; script PowerShell, NSIS hooks và bộ cài chỉ được kiểm tra qua job CI Windows (cài im lặng, kiểm tra dịch vụ, health, backup, role không phải superuser). Cần thử lại trên máy Windows thật trước khi dùng.
- Bản v0.2 làm theo đúng phạm vi bản demo: **không có giá vốn/giá bán, hoá đơn, nhà cung cấp, đơn mua, lô/hạn dùng, xuất/nhập Excel, in chứng từ** (các chức năng này của v0.1 đã bỏ theo yêu cầu mới).
- Ngày nghiệp vụ (số phiếu, báo cáo theo ngày) lấy theo giờ của máy tính chạy ứng dụng.
- Không ký số (code signing) bộ cài: Windows SmartScreen sẽ cảnh báo.
- Không có cập nhật tự động; cài bản mới đè lên bản cũ (dữ liệu giữ nguyên, migration tự chạy khi mở).
- Một máy một người dùng tại một thời điểm (ứng dụng desktop, không phải client/server nhiều máy).
