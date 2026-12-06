// End-to-end smoke test of the real UI against the real backend (dev RPC bridge + PostgreSQL).
// Usage: start `npm run dev:web` with an EMPTY database, then `node e2e/smoke.mjs`.
import { createRequire } from "node:module";

// Playwright is resolved like require() so a globally installed copy works too.
const { chromium } = createRequire(import.meta.url)("playwright");

const BASE = process.env.WMS_UI ?? "http://127.0.0.1:1420";
const SHOTS = process.env.WMS_SHOTS ?? "test-results";
const errors = [];
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
page.on("console", (m) => m.type() === "error" && errors.push(`[${cur}] ${m.text()} ${JSON.stringify(m.args().length)}`));
page.on("pageerror", (e) => errors.push(String(e)));

let cur = "";
const step = (s) => { cur = s; console.log("•", s); };
const toast = (re) => page.locator(".toast").filter({ hasText: re }).first().waitFor({ timeout: 10000 });
const nav = (label) => page.locator(".nav").getByRole("button", { name: label }).click();
const shot = (name) => page.screenshot({ path: `${SHOTS}/${name}.png` });
const field = (label) => page.locator("label.field").filter({ hasText: label }).locator("input, select");
const tile = (name) => page.locator(".ptile").filter({ hasText: name }).first();
const slip = () => page.locator(".qe-slip");

async function login(user, pass) {
  await page.getByText("Đăng nhập để bắt đầu").waitFor();
  await field("Tên đăng nhập").fill(user);
  await field("Mật khẩu").fill(pass);
  await page.getByRole("button", { name: "Đăng nhập" }).click();
}
async function logout() {
  await page.locator(".nav-user").getByRole("button", { name: "Đăng xuất" }).click();
}
async function firstLogin(user) {
  await login(user, "kho12345");
  await page.getByText("Đặt mật khẩu mới").first().waitFor();
  await field("Mật khẩu tạm thời").fill("kho12345");
  await field("Mật khẩu mới (ít nhất").fill("Moi12345");
  await field("Nhập lại mật khẩu mới").fill("Moi12345");
  await page.getByRole("button", { name: "Đổi mật khẩu" }).click();
  await page.locator(".nav").waitFor();
}
/** Taps a product tile, types the quantity on the numpad and adds it to the slip. */
async function pick(name, qty) {
  await tile(name).click();
  for (const ch of String(qty)) await page.locator(".numpad").getByRole("button", { name: ch, exact: true }).click();
  await page.locator(".sheet").getByRole("button", { name: /Thêm vào phiếu|Cập nhật/ }).click();
}

try {
  step("first-run setup");
  await page.goto(BASE);
  await page.getByText("Thiết lập lần đầu").waitFor();
  await field("Tên chi nhánh").fill("Chi nhánh Demo");
  await field("Họ tên").fill("Quản Trị");
  await field("Tên đăng nhập").fill("admin");
  await field("Mật khẩu (ít nhất").fill("Admin1234");
  await field("Nhập lại").fill("Admin1234");
  await page.getByRole("button", { name: "Bắt đầu sử dụng" }).click();
  await page.getByRole("heading", { name: "Báo cáo" }).waitFor();

  step("load sample data");
  await nav("Hệ thống");
  await page.getByRole("tab", { name: "Dữ liệu" }).click();
  await page.getByRole("button", { name: "Nạp dữ liệu mẫu" }).click();
  await page.locator(".sheet").getByRole("button", { name: "Nạp dữ liệu mẫu" }).click();
  await toast(/Đã nạp dữ liệu mẫu/);

  step("reports: stock matrix and reconciliation");
  await nav("Báo cáo");
  await page.locator("table").getByText("Nước suối Aquafina 500ml").waitFor();
  await shot("baocao-ton");
  await page.getByRole("tab", { name: "Đối chiếu" }).click();
  await page.getByText("Tồn đầu + Nhập").waitFor();
  await page.getByRole("button", { name: "Hôm qua" }).click();
  await page.locator("table").getByText("Bánh mì que").waitFor();
  await shot("baocao-doichieu");
  await page.getByRole("tab", { name: "Thất thoát" }).click();
  await page.locator(".loss-row").filter({ hasText: "Lầu 1 - Khu A" }).waitFor();
  await shot("baocao-thatthoat");

  step("every menu opens");
  for (const label of ["Ca làm việc", "Khu của tôi", "Kho tổng", "Theo khu", "Luân chuyển", "Kiểm kê", "Điều chỉnh", "Lịch sử", "Danh mục"]) {
    await nav(label);
    await page.locator("main .page").first().waitFor();
    await page.waitForTimeout(250);
  }
  await logout();

  step("nv01: works in the assigned area without a shift, receive and sell");
  await firstLogin("nv01");
  await page.getByText(/Khu của tôi ·/).waitFor();
  await page.getByRole("heading", { name: "Lầu 1 - Khu A" }).waitFor();
  await page.locator(".action").filter({ hasText: "Nhận thêm" }).click();
  await pick("Coca-Cola", 24);
  await pick("Nước suối Aquafina", 12);
  await slip().getByRole("button", { name: /Nhận hàng/ }).click();
  await toast(/Đã nhận 2 mặt hàng · PX-/);
  await page.getByRole("button", { name: "‹ Quay lại" }).click();
  await page.locator(".stock-list").getByText("Coca-Cola lon 330ml").waitFor();
  await shot("nv-trongca");
  await page.locator(".action").filter({ hasText: "Bán hàng" }).click();
  await pick("Coca-Cola", 10);
  await slip().getByRole("button", { name: /Ghi bán/ }).click();
  await toast(/Đã bán 1 mặt hàng · PB-/);
  await page.getByRole("button", { name: "‹ Quay lại" }).click();
  if (await page.locator(".action").filter({ hasText: "Kết ca" }).count()) throw new Error("staff must not close their shift");
  await nav("Lịch sử");
  await page.locator(".voucher").first().waitFor();
  await shot("nv-lichsu");
  await logout();

  step("nv02 works in Khu B");
  await firstLogin("nv02");
  await page.getByRole("heading", { name: "Lầu 1 - Khu B" }).waitFor();
  await page.locator(".shift-banner").getByText(/\d{2}\/\d{2}\/\d{4}/).waitFor();
  await logout();

  step("thukho: receive from supplier, send to an area, end the day, close and reopen the shift");
  await firstLogin("thukho");
  await page.getByRole("heading", { name: "Ca làm việc" }).waitFor();
  await page.getByText(/Đang trong ca ·/).waitFor();
  await nav("Kho tổng");
  await pick("Sting", 48);
  await slip().getByPlaceholder(/Nhà cung cấp/).fill("HĐ 0001");
  await slip().getByRole("button", { name: /Ghi nhập kho/ }).click();
  await toast(/Đã nhập 1 mặt hàng · PN-/);
  await page.getByRole("tab", { name: "Xuất sang khu" }).click();
  await page.getByRole("radio", { name: "Lầu 3 - Cafe" }).click();
  await pick("Sting", 6);
  await slip().getByRole("button", { name: /Xuất sang khu/ }).click();
  await toast(/Đã xuất/);
  // end of day: the warehouse counts what Khu A brings back and takes it in
  await nav("Kiểm kê");
  await page.getByRole("radio", { name: "Lầu 1 - Khu A" }).click();
  await page.getByRole("button", { name: /Đếm & nhận hết hàng về kho/ }).click();
  await page.getByRole("heading", { name: "Đếm & nhận hàng về kho" }).waitFor();
  // Coca: 14 on record, counted 13 → shortage 1; Aquafina left as "đủ"
  await page.locator(".count-row").filter({ hasText: "Coca-Cola" }).locator(".count-val").click();
  for (const ch of "13") await page.locator(".numpad").getByRole("button", { name: ch, exact: true }).click();
  await page.locator(".sheet").getByRole("button", { name: "Lưu số đếm" }).click();
  await page.locator(".count-row").filter({ hasText: "Coca-Cola" }).getByText("Thiếu 1").waitFor();
  await page.getByRole("button", { name: "Nhập hàng về kho", exact: true }).click();
  await page.locator(".sheet").getByRole("button", { name: "Xác nhận" }).click();
  await page.getByRole("heading", { name: "Đã nhận hàng về kho" }).waitFor();
  await page.getByText("Hàng thiếu được ghi thất thoát").waitFor();
  await page.getByRole("button", { name: "Xong" }).click();
  await nav("Ca làm việc");
  await page.locator(".shift-banner").getByRole("button", { name: "Kết ca" }).click();
  await page.locator(".sheet").getByText(/Các khu còn hàng: .*Lầu 1 - Khu B.*Kết ca sẽ tự nhận hết về kho tổng/).waitFor();
  await shot("thukho-ketca");
  await page.locator(".sheet").getByRole("button", { name: "Kết ca", exact: true }).click();
  await toast(/Đã kết ca/);
  await page.getByRole("button", { name: "Mở ca" }).click();
  await toast(/Đã mở ca/);
  await page.getByText(/Phạm Thủ Kho/).first().waitFor();
  await shot("thukho-calamviec");
  await nav("Kho tổng");
  await page.getByRole("tab", { name: "Khu đền hàng" }).click();
  await page.locator(".dh-group").filter({ hasText: "Lầu 1 - Khu A" }).getByText(/Nhân viên ca: Nguyễn Văn An/).first().waitFor();
  await shot("thukho-denhang");
  await page.locator(".nav").getByRole("button", { name: "Điều chỉnh" }).waitFor({ state: "detached", timeout: 1000 }).catch(() => {
    throw new Error("Thủ kho must not see Điều chỉnh");
  });
  await logout();

  step("admin: adjustment needs a reason, stock count, catalog, backup");
  await login("admin", "Admin1234");
  await nav("Điều chỉnh");
  // closing the shift emptied the areas, so adjust kho tổng
  await page.getByRole("radio", { name: /Kho tổng/ }).first().click();
  await pick("Sting", 1);
  await slip().getByRole("button", { name: /Ghi điều chỉnh/ }).click();
  await toast(/Vui lòng ghi lý do/);
  await slip().getByPlaceholder("Lý do (bắt buộc)").fill("Hỏng 1 chai");
  await slip().getByRole("button", { name: /Ghi điều chỉnh/ }).click();
  await toast(/Đã ghi 1 mặt hàng · DC-/);
  await nav("Kiểm kê");
  await page.getByRole("radio", { name: "Kho tổng (Sảnh)" }).click();
  await page.locator(".count-row").first().waitFor();
  await page.getByRole("button", { name: "Ghi kiểm kê" }).waitFor();
  await field("Nhân viên chịu trách nhiệm").selectOption({ label: "TK001 · Phạm Thủ Kho" });
  await page.locator(".count-row").filter({ hasText: "Bánh mì que" }).getByRole("button", { name: /đủ/ }).click();
  await page.getByRole("button", { name: "Ghi kiểm kê" }).click();
  await toast(/Đã ghi kiểm kê/);
  await nav("Danh mục");
  await page.getByRole("button", { name: "Thêm sản phẩm" }).click();
  await field("Mã hàng").fill("TS001");
  await field("Tên hàng").fill("Trà sữa trân châu");
  await field("Đơn vị tính").fill("ly");
  await page.locator(".sheet").getByRole("button", { name: "Lưu" }).click();
  await toast(/Đã lưu sản phẩm/);
  await page.getByText("Trà sữa trân châu").waitFor();
  await shot("admin-danhmuc");
  // a used product can only be stopped; a new one can be deleted
  await page.locator(".cat-list li").filter({ hasText: "Pepsi" }).getByRole("button", { name: "Xoá" }).click();
  const before = errors.length;
  await page.locator(".sheet").getByRole("button", { name: "Xoá" }).click();
  await toast(/Hãy dùng Ngưng/);
  errors.splice(before); // the refused delete logs its 400 response
  await page.locator(".cat-list li").filter({ hasText: "Trà sữa trân châu" }).getByRole("button", { name: "Xoá" }).click();
  await page.locator(".sheet").getByRole("button", { name: "Xoá" }).click();
  await toast(/Đã xoá sản phẩm/);
  await page.getByText("Trà sữa trân châu").waitFor({ state: "detached" });
  await nav("Hệ thống");
  await page.getByRole("button", { name: "Sao lưu ngay" }).click();
  await toast(/Đã sao lưu/);
  await page.getByRole("tab", { name: "Dữ liệu" }).click();
  await page.getByRole("button", { name: "Chạy kiểm tra" }).click();
  await page.getByText("Dữ liệu nhất quán").waitFor();
  await shot("admin-hethong");
  await page.getByRole("tab", { name: "Nhật ký" }).click();
  await page.locator("table").getByText("Mở ca", { exact: true }).first().waitFor();
  if (await page.getByRole("columnheader", { name: "Chi tiết" }).count()) throw new Error("audit details must be hidden");
  await shot("admin-nhatky");
  await page.getByRole("tab", { name: "Phân quyền" }).click();
  await page.getByRole("tab", { name: "Quản lý" }).click();
  await page.getByRole("checkbox", { name: /Thêm \/ sửa danh mục/ }).check();
  await page.getByRole("button", { name: "Lưu quyền cho Quản lý" }).click();
  await toast(/Đã lưu quyền cho Quản lý/);
  await shot("admin-phanquyen");

  step("admin: assign staff to an area in Theo khu");
  await nav("Theo khu");
  await page.getByRole("radio", { name: "Lầu 2 - Food court" }).click();
  await page.getByRole("heading", { name: "Nhân viên phụ trách khu" }).waitFor();
  await page.getByRole("checkbox", { name: /Nguyễn Văn An/ }).click();
  await page.getByRole("button", { name: "Lưu phân khu (1 nhân viên)" }).click();
  await toast(/Đã phân nhân viên cho Lầu 2/);
  await page.getByRole("checkbox", { name: /Nguyễn Văn An/, checked: true }).waitFor();
  await shot("admin-theokhu-ca");

  step("admin: end-of-day count of an area");
  // the shift close emptied Khu B: it receives goods again first
  await page.getByRole("radio", { name: "Lầu 1 - Khu B" }).click();
  await page.locator(".action").filter({ hasText: "Nhận thêm" }).click();
  await pick("Pepsi", 22);
  await slip().getByRole("button", { name: /Nhận hàng/ }).click();
  await toast(/Đã nhận 1 mặt hàng · PX-/);
  await page.getByRole("button", { name: /Quay lại/ }).first().click();
  await nav("Kiểm kê");
  await page.getByRole("radio", { name: "Lầu 1 - Khu B" }).click();
  await page.getByRole("button", { name: /Đếm & nhận hết hàng về kho/ }).click();
  await page.locator(".count-row").filter({ hasText: "Pepsi" }).locator(".count-val").click();
  for (const ch of "20") await page.locator(".numpad").getByRole("button", { name: ch, exact: true }).click();
  await page.locator(".sheet").getByRole("button", { name: "Lưu số đếm" }).click();
  await page.getByRole("button", { name: "Nhập hàng về kho", exact: true }).click();
  await page.locator(".sheet").getByRole("button", { name: "Xác nhận" }).click();
  await page.locator(".stock-list li").filter({ hasText: "Pepsi" }).getByText("−2").waitFor();
  await page.getByRole("button", { name: "Xong" }).click();
  // a plain count leaves the goods in the area
  await page.getByRole("radio", { name: "Lầu 1 - Khu B" }).click();
  await page.getByRole("button", { name: "Chỉ kiểm kê, để hàng tại khu" }).click();
  await page.getByText(/Thiếu hàng sẽ ghi cho/).waitFor();
  await page.getByRole("button", { name: "Ghi kiểm kê" }).waitFor();
  await nav("Kho tổng");
  await page.getByRole("tab", { name: "Khu đền hàng" }).click();
  await page.locator(".dh-group").filter({ hasText: "Lầu 1 - Khu B" }).locator(".dh-share").getByText(/Chia đều cho nhân viên trực khu|chưa chia/).first().waitFor();
  await shot("admin-khudenhang");
  await page.getByRole("button", { name: "Tạo thông báo nhóm" }).click();
  const msg = await page.getByRole("textbox", { name: "Nội dung thông báo" }).inputValue();
  if (!/THÔNG BÁO ĐỀN HÀNG[\s\S]*LẦU 1 - KHU B[\s\S]*TỔNG CẦN ĐÓNG/.test(msg)) throw new Error("bad group message:\n" + msg);
  await shot("admin-thongbao");
  await page.keyboard.press("Escape");
  const muc = page.getByRole("textbox", { name: "Mức phạt nhập hàng không báo" });
  await muc.fill("20000");
  await muc.press("Enter");
  await toast(/Mức phạt nhập hàng không báo: 20\.000 đ/);

  step("admin: return goods the area took without reporting, the area is fined until paid");
  await nav("Theo khu");
  await page.getByRole("radio", { name: "Lầu 1 - Khu B" }).click();
  await page.locator(".action").filter({ hasText: "Trả về kho" }).click();
  await pick("Pepsi", 3);
  await slip().getByText(/khu đã nhập hàng mà không báo/).waitFor();
  await slip().getByRole("button", { name: /Trả về kho tổng/ }).click();
  await toast(/Khu bị phạt 20\.000 đ vì nhập hàng không báo/);
  await page.getByRole("button", { name: /Quay lại|←/ }).first().click();
  await page.locator(".penalty").getByText(/Lầu 1 - Khu B: phạt 20\.000 đ chưa đóng/).waitFor();
  await page.getByRole("radio", { name: /⚠ Lầu 1 - Khu B · bị phạt/ }).waitFor();
  await shot("admin-phat-khu");
  await nav("Kho tổng");
  await page.getByRole("tab", { name: "Khu đền hàng" }).click();
  await page.locator(".dh-row").filter({ hasText: "Phạt nhập hàng không báo" }).getByRole("checkbox").check();
  await toast(/Đã đóng: Lầu 1 - Khu B/);
  await nav("Theo khu");
  await page.getByRole("heading", { name: "Thao tác theo khu" }).waitFor();
  if (await page.locator(".penalty").count()) throw new Error("penalty banner still shown after paying");

  step("admin: borrow from another branch, return part of it");
  await nav("Mượn – trả");
  await page.getByRole("radio", { name: "Chi nhánh Quận 1" }).click();
  await pick("Sting", 10);
  await slip().getByRole("button", { name: /Ghi mượn/ }).click();
  await toast(/Đã mượn 1 mặt hàng · MV-/);
  await page.getByRole("tab", { name: "Trả hàng mượn" }).click();
  await pick("Sting", 4);
  await slip().getByRole("button", { name: /Ghi trả/ }).click();
  await toast(/Đã trả 1 mặt hàng · TM-/);
  await page.getByRole("tab", { name: "Công nợ hàng" }).click();
  await page.locator(".stock-list li").filter({ hasText: "mình đang nợ họ" }).filter({ hasText: "6" }).waitFor();
  await shot("admin-muontra");

  step("quanly: gets catalog editing once the admin allows it");
  await logout();
  await firstLogin("quanly");
  await nav("Danh mục");
  await page.getByRole("button", { name: "Thêm sản phẩm" }).waitFor();
  await logout();
  await login("admin", "Admin1234");

  step("phone layout");
  await page.setViewportSize({ width: 390, height: 844 });
  await nav("Theo khu");
  await page.getByRole("radio", { name: "Lầu 1 - Khu B" }).click();
  await page.locator(".action").filter({ hasText: "Bán hàng" }).click();
  await pick("Pepsi", 2);
  await page.locator(".slip-bar").getByText("1 mặt hàng").waitFor();
  await shot("phone-ban");

  const real = errors.filter((e) => !e.includes("favicon"));
  if (real.length) throw new Error("Console errors:\n" + real.join("\n"));
  console.log("✓ smoke test passed");
} catch (e) {
  await shot("failure").catch(() => undefined);
  console.error("✗", e);
  process.exitCode = 1;
} finally {
  await browser.close();
}
