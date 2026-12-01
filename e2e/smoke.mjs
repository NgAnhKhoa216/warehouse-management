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
page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
page.on("pageerror", (e) => errors.push(String(e)));
page.on("dialog", (d) => d.accept(d.defaultValue()));

const step = (s) => console.log("•", s);
const toast = async (re) => page.locator("[data-sonner-toast]").filter({ hasText: re }).first().waitFor({ timeout: 10000 });

try {
  step("first-run setup");
  await page.goto(BASE);
  await page.getByText("Thiết lập lần đầu").waitFor();
  const inputs = page.locator("form input");
  await inputs.nth(0).fill("Công ty TNHH Demo");
  await inputs.nth(1).fill("Quản Trị");
  await inputs.nth(2).fill("admin");
  await inputs.nth(3).fill("Admin1234");
  await inputs.nth(4).fill("Admin1234");
  await page.getByRole("button", { name: "Bắt đầu sử dụng" }).click();
  await page.getByRole("heading", { name: "Tổng quan kho" }).waitFor();

  step("load sample data");
  await page.goto(`${BASE}/#/system`);
  await page.getByRole("button", { name: "Nạp dữ liệu mẫu" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Xác nhận" }).click();
  await toast(/Đã nạp dữ liệu mẫu/);

  step("dashboard shows data");
  await page.goto(`${BASE}/#/`);
  await page.getByText("Giá trị tồn kho").waitFor();
  await page.waitForTimeout(800);
  await page.screenshot({ path: `${SHOTS}/dashboard.png` });

  for (const r of ["products", "warehouses", "suppliers", "inventory", "inventory?tab=movements", "inventory?tab=lots", "receipts", "issues", "transfers",
                   "adjustments", "counts", "purchase-orders", "reports", "reports?r=valuation", "reports?r=lots", "users", "audit", "system"]) {
    step(`open /${r}`);
    await page.goto(`${BASE}/#/${r}`);
    await page.locator("main h1").first().waitFor();
    await page.waitForTimeout(400);
  }
  await page.goto(`${BASE}/#/products`);
  await page.locator("tbody tr").first().waitFor();
  await page.screenshot({ path: `${SHOTS}/products.png` });

  step("create and post a goods receipt via barcode/SKU entry");
  await page.goto(`${BASE}/#/receipts/new`);
  const picker = page.getByLabel("Tìm sản phẩm");
  await picker.fill("ELEC-002");
  await picker.press("Enter");
  await page.locator("tbody tr").filter({ hasText: "ELEC-002" }).waitFor();
  const qtyInput = page.locator("tbody tr").filter({ hasText: "ELEC-002" }).locator("input[inputmode=decimal]").first();
  await qtyInput.fill("25");
  await page.getByRole("button", { name: "Lưu nháp" }).click();
  await toast(/Đã lưu phiếu nhập/);
  await page.waitForURL(/receipts\/[0-9a-f-]{36}/);
  await page.getByRole("button", { name: "Xác nhận nhập kho" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Xác nhận nhập kho" }).click();
  await toast(/Đã ghi sổ phiếu nhập/);
  await page.getByText("Đã ghi sổ").first().waitFor();
  await page.screenshot({ path: `${SHOTS}/receipt-posted.png` });

  step("issue more than available is rejected");
  await page.goto(`${BASE}/#/issues/new`);
  await page.getByLabel("Tìm sản phẩm").fill("TOOL-001");
  await page.getByLabel("Tìm sản phẩm").press("Enter");
  const row = page.locator("tbody tr").filter({ hasText: "TOOL-001" });
  await row.waitFor();
  await row.locator("input[inputmode=decimal]").fill("99999");
  await page.getByRole("button", { name: "Lưu nháp" }).click();
  await toast(/Đã lưu phiếu xuất/);
  await page.waitForURL(/issues\/[0-9a-f-]{36}/);
  await page.getByRole("button", { name: "Xác nhận xuất kho" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Xác nhận xuất kho" }).click();
  await toast(/Không đủ tồn kho/);
  await page.getByText("Nháp").first().waitFor();

  step("dark mode + product detail");
  await page.goto(`${BASE}/#/products`);
  await page.getByRole("button", { name: "Giao diện" }).click();
  await page.getByRole("menuitem", { name: "Tối" }).click();
  await page.locator("tbody tr").first().click();
  await page.getByText("Lịch sử biến động").waitFor();
  await page.screenshot({ path: `${SHOTS}/product-detail-dark.png` });

  step("logout and login again");
  await page.getByRole("button", { name: /Quản Trị/ }).click();
  await page.getByRole("menuitem", { name: "Đăng xuất" }).click();
  await page.getByRole("heading", { name: "Đăng nhập" }).waitFor();
  await page.locator("form input").nth(0).fill("admin");
  await page.locator("form input").nth(1).fill("wrong-pass1");
  await page.getByRole("button", { name: "Đăng nhập" }).click();
  await page.getByText("Sai tên đăng nhập hoặc mật khẩu").waitFor();
  await page.locator("form input").nth(1).fill("Admin1234");
  await page.getByRole("button", { name: "Đăng nhập" }).click();
  await page.getByRole("link", { name: "Tổng quan" }).waitFor();

  const relevant = errors.filter((e) => !/Download the React DevTools|favicon|icon\.png|status of 400/.test(e));
  if (relevant.length) {
    console.error("Console errors:\n" + relevant.join("\n"));
    process.exitCode = 1;
  } else console.log("✓ smoke test passed");
} catch (e) {
  console.error("✗", e.message);
  await page.screenshot({ path: `${SHOTS}/failure.png` }).catch(() => {});
  console.error(errors.join("\n"));
  process.exitCode = 1;
} finally {
  await browser.close();
}
