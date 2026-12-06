// Day-to-day screens: Ca làm việc, Khu của tôi, Kho tổng (+ đền hàng), Theo khu, Luân chuyển, Kiểm kê, Điều chỉnh.
import { useEffect, useMemo, useState } from "react";
import { call } from "@/lib/api";
import { fmt, money, norm, time, day, round3, splitMoney, today, weekday } from "@/lib/kho";
import type { Location, Row } from "@/types";
import { ActionGrid, AreaMode, CountList, LocationStock, ModeHead, PenaltyBanner, QuickEntry, countTotals, post, toCountRows } from "@/entry";
import type { Penalty } from "@/entry";
import { Chips, Empty, Field, Sheet, StockList, Tabs, khoTong, rows, toast, toastError, useApp, useLoad } from "@/ui";

// ================= Ca làm việc (kho) =================
/** The warehouse's working shift: Quản trị / Thủ kho open it in the morning and close it once the areas are counted. */
export function CaLamViecPage() {
  const shift = useLoad(() => call<Row | null>("ca.current"), []);
  const [tick, setTick] = useState(0);
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const s = shift.data;
  // areas still holding goods: the warehouse has not taken them back yet
  const pending = useLoad(() => rows("kho.stock"), [confirm]);
  const { locations } = useApp();
  const areaIds = new Set(locations.filter((l) => l.loai === "KHU_LAU").map((l) => l.id));
  const notBack = [...new Set((pending.data ?? []).filter((x) => areaIds.has(x.location_id) && x.so_luong_ton !== 0).map((x) => x.location_ten as string))];
  const run = async (f: () => Promise<unknown>, msg: string) => {
    setBusy(true);
    try {
      await f();
      toast(msg);
      setConfirm(false);
      shift.reload();
      setTick((t) => t + 1);
    } catch (e) {
      toastError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="page page-flow">
      <header className="page-head">
        <h1>Ca làm việc</h1>
        <p>Ca làm việc của kho trong ngày. Quản trị hoặc Thủ kho mở ca đầu ngày và kết ca khi đã kiểm kê, nhận lại hàng các khu.</p>
      </header>
      {shift.loading && !s ? <Empty>Đang tải…</Empty> : s ? (
        <>
          <header className="shift-banner">
            <div>
              <p className="shift-label">Đang trong ca · {weekday(s.ngay)}</p>
              <h1>Mở lúc {time(s.thoi_gian_bat_dau)}</h1>
              <p className="shift-time">Người mở: {s.nguoi_mo ?? "—"}</p>
            </div>
            <button className="btn btn-primary tone-tra" onClick={() => setConfirm(true)}>Kết ca</button>
          </header>
          {s.ngay < today() && <p className="warn">Ca này mở từ ngày {day(s.ngay)} và chưa kết.</p>}
        </>
      ) : (
        <section className="panel">
          <div className="panel-head">
            <h2>Chưa mở ca · {weekday(today())}</h2>
            <p className="muted">Phiếu ghi khi chưa mở ca vẫn được lưu nhưng không thuộc ca nào.</p>
          </div>
          <button className="btn btn-primary btn-xl tone-nhap" disabled={busy} onClick={() => run(() => call("ca.mo"), "Đã mở ca")}>Mở ca</button>
        </section>
      )}
      <ShiftHistory tick={tick} />
      <Sheet open={confirm} onClose={() => setConfirm(false)} title="Kết ca" tone="tra">
        {s && (
          <div className="confirm-body">
            <p>Ca {weekday(s.ngay)}, mở lúc {time(s.thoi_gian_bat_dau)}. Sau khi kết ca, phiếu của ca bị khoá.</p>
            {notBack.length > 0
              ? <p className="warn">Các khu còn hàng: {notBack.join(", ")}. Kết ca sẽ tự nhận hết về kho tổng theo số trên máy (không ghi thất thoát). Muốn ghi thiếu hàng thì vào Kiểm kê đếm trước.</p>
              : <p className="ok-box">Các khu đã trả hết hàng về kho.</p>}
            <p>Kết ca sẽ đặt lại toàn bộ: các khu về 0, bỏ phân khu của nhân viên. Chỉ giữ tồn kho tổng và các khoản đền/phạt chưa đóng.</p>
            <button className="btn btn-primary btn-xl" disabled={busy} onClick={() => run(() => call("ca.ket", { shift_id: s.id }), "Đã kết ca")}>{busy ? "Đang kết ca…" : "Kết ca"}</button>
          </div>
        )}
      </Sheet>
    </div>
  );
}

/** Shifts of the last 14 days: date, opened / closed time and by whom. */
function ShiftHistory({ tick }: { tick: number }) {
  const list = useLoad(() => rows("ca.list", { from: today(13), to: today() }), [tick]);
  return (
    <section className="panel">
      <h2>Lịch sử ca (14 ngày)</h2>
      {list.loading ? <Empty>Đang tải…</Empty> : !list.data?.length ? <Empty>Chưa có ca nào.</Empty> : (
        <div className="table-wrap">
          <table className="table">
            <thead><tr><th>Ngày</th><th>Mở ca</th><th>Kết ca</th></tr></thead>
            <tbody>
              {list.data.map((r) => (
                <tr key={r.id}>
                  <td>{weekday(r.ngay)}</td>
                  <td>{time(r.thoi_gian_bat_dau)}{r.nguoi_mo ? ` · ${r.nguoi_mo}` : ""}</td>
                  <td>{r.thoi_gian_ket_thuc ? `${time(r.thoi_gian_ket_thuc)} · ${new Date(r.thoi_gian_ket_thuc).toLocaleDateString("vi-VN")}${r.nguoi_ket ? ` · ${r.nguoi_ket}` : ""}` : <b className="pos">Đang mở</b>}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

// ================= Khu của tôi (nhân viên khu) =================
export function KhuCuaToiPage() {
  const { user, employees, locations } = useApp();
  const [mode, setMode] = useState("home");
  const [tick, setTick] = useState(0);
  const khuId = employees.find((e) => e.id === user.employee_id)?.khu_id;
  const khu = locations.find((l) => l.id === khuId && l.loai === "KHU_LAU" && l.dang_hoat_dong);
  const back = () => { setMode("home"); setTick((t) => t + 1); };
  const phat = useLoad(() => rows<Penalty>("denhang.phat"), [tick]);
  if (!khu) {
    return (
      <div className="page page-flow">
        <header className="page-head"><h1>Khu của tôi</h1><p>{weekday(today())}</p></header>
        <Empty>{user.employee_id ? "Bạn chưa được phân khu. Quản lý hoặc Thủ kho chọn trong mục Theo khu." : "Tài khoản này không gắn với nhân viên."}</Empty>
      </div>
    );
  }
  if (mode !== "home") return <AreaMode khu={khu} mode={mode} onBack={back} />;
  return (
    <div className="page page-flow">
      <header className="shift-banner">
        <div>
          <p className="shift-label">Khu của tôi · {weekday(today())}</p>
          <h1>{khu.ten}</h1>
        </div>
      </header>
      <PenaltyBanner items={phat.data} />
      <ActionGrid actions={["ban", "nhap", "chuyen", "tra"]} onPick={setMode} />
      <p className="muted">Cuối ngày kho kiểm kê khu và nhận lại hàng.</p>
      <AreaToday khu={khu} tick={tick} />
    </div>
  );
}

function AreaToday({ khu, tick }: { khu: Location; tick: number }) {
  const d = useLoad(() => Promise.all([rows("kho.stock", { location_id: khu.id }), rows("lichsu.list", { ngay: today() })]), [tick]);
  const [stock, moves] = d.data ?? [[], []];
  const sum = (t: string) => round3(moves.filter((m) => m.loai_phieu === t).reduce((s, m) => s + m.so_luong, 0));
  return (
    <section className="panel">
      <div className="panel-head">
        <h2>Hàng đang có tại khu</h2>
        <p className="muted">Hôm nay bạn: nhận {fmt(sum("XUAT_KHO_TONG_SANG_KHU"))} · bán {fmt(sum("BAN_RA"))} · chuyển đi {fmt(sum("LUAN_CHUYEN"))} · trả {fmt(sum("TRA_VE_KHO_TONG"))}</p>
      </div>
      <StockList items={stock} empty="Khu chưa có hàng. Chạm “Nhận thêm” để lấy hàng từ kho tổng." />
    </section>
  );
}

/** End of day at an area: count what came back, book shortages to the area, take everything back into kho tổng. */
function AreaReturn({ khu, head, onDone }: { khu: Location; head: React.ReactNode; onDone: () => void }) {
  const { products } = useApp();
  const stock = useLoad(() => rows("kho.stock", { location_id: khu.id }), []);
  const [counts, setCounts] = useState<Map<number, number>>(new Map());
  const [confirm, setConfirm] = useState(false);
  const [result, setResult] = useState<Row | null>(null);
  const [busy, setBusy] = useState(false);
  const base = useMemo(() => toCountRows(stock.data, products), [stock.data, products]);
  const { thieu, thua } = countTotals(base, counts);
  const traVe = round3(
    base.reduce((s, r) => s + (counts.has(r.product.id) ? counts.get(r.product.id)! : Math.max(0, r.he_thong)), 0) +
      [...counts].filter(([id]) => !base.some((r) => r.product.id === id)).reduce((s, [, q]) => s + q, 0),
  );
  const name = (id: number) => products.find((p) => p.id === id)?.ten_hang;
  const close = async () => {
    setBusy(true);
    try {
      setResult(await call<Row>("kiemke.tra_kho", { khu_id: khu.id, counts: [...counts].map(([product_id, q]) => ({ product_id, so_luong_thuc_te: q })) }));
      setConfirm(false);
    } catch (e) {
      toastError(e);
    } finally {
      setBusy(false);
    }
  };
  if (result) {
    const lost = (result.reconciled as Row[]).filter((r) => r.that_thoat > 0);
    return (
      <div className="page page-flow">
        <header className="page-head"><h1>Đã nhận hàng về kho</h1><p>{khu.ten} · {weekday(today())} lúc {time(new Date().toISOString())}. Hàng thực tế đã được nhập lại kho tổng.</p></header>
        <section className="panel">
          <h2>{lost.length ? `Hàng thiếu được ghi thất thoát (${khu.ten} đền hàng)` : "Không có hàng thiếu"}</h2>
          {lost.length > 0 && (
            <ul className="stock-list">
              {lost.map((r) => <li key={r.product_id}><span>{name(r.product_id)}</span><b className="neg">−{fmt(r.that_thoat)}</b></li>)}
            </ul>
          )}
          <p className="muted">Phiếu đã tạo: {(result.vouchers as Row[]).map((v) => v.so_phieu).join(", ") || "không có"}</p>
        </section>
        <button className="btn btn-primary btn-xl" onClick={onDone}>Xong</button>
      </div>
    );
  }
  const negatives = base.filter((r) => r.he_thong < 0).length;
  return (
    <div className="page page-flow">
      {head}
      <p className="lead">Đếm hàng {khu.ten} trả về: chạm <b>Đủ</b> nếu khớp hoặc nhập số đếm; dòng không đếm tính là đủ. Hàng đếm được nhập lại kho tổng, phần thiếu {khu.ten} đền.</p>
      {negatives > 0 && <p className="warn">Có {negatives} món đang âm do bán/chuyển vượt số đã nhận. Khi nhận hàng sẽ ghi phiếu điều chỉnh bù về 0 để quản lý kiểm tra.</p>}
      {stock.loading ? <Empty>Đang tải…</Empty> : <CountList rows={base} counts={counts} setCounts={setCounts} tone="tra" />}
      <div className="close-summary">
        <div><small>Thiếu</small><b className={thieu ? "neg" : ""}>{fmt(thieu)}</b></div>
        <div><small>Thừa</small><b className={thua ? "pos" : ""}>{fmt(thua)}</b></div>
        <div><small>Trả về kho tổng</small><b>{fmt(traVe)}</b></div>
      </div>
      <button className="btn btn-primary btn-xl tone-tra" onClick={() => setConfirm(true)}>Nhập hàng về kho</button>
      <Sheet open={confirm} onClose={() => setConfirm(false)} title="Xác nhận nhận hàng" tone="tra">
        <div className="confirm-body">
          <p>Phiếu đã ghi không sửa được.</p>
          {thieu > 0 && <p className="warn">Thiếu {fmt(thieu)} sản phẩm sẽ được ghi thất thoát, {khu.ten} đền hàng.</p>}
          <p>Nhập lại kho tổng: <b>{fmt(traVe)}</b> sản phẩm.</p>
          <button className="btn btn-primary btn-xl" disabled={busy} onClick={close}>{busy ? "Đang ghi…" : "Xác nhận"}</button>
        </div>
      </Sheet>
    </div>
  );
}

// ================= Kho tổng =================
export function KhoPage() {
  const { locations, can } = useApp();
  const kho = khoTong(locations);
  const tabs = [
    ...(can("phieu.NHAP_KHO_TONG") ? [{ value: "nhap", label: "Nhập từ NCC" }, { value: "xuat", label: "Xuất sang khu" }] : []),
    { value: "sanh", label: "Bán tại sảnh" },
    { value: "ton", label: "Tồn kho tổng" },
    ...(can("denhang") ? [{ value: "den", label: "Khu đền hàng" }] : []),
  ];
  const [tab, setTab] = useState(tabs[0].value);
  const [dest, setDest] = useState<number | null>(null);
  return (
    <div className="page page-flow">
      <header className="page-head"><h1>Kho tổng</h1></header>
      <Tabs tabs={tabs} value={tab} onChange={setTab} />
      {tab === "nhap" && (
        <QuickEntry key="nhap" tone="nhap" actionLabel="Ghi nhập kho" doneLabel="Đã nhập" notePlaceholder="Nhà cung cấp / số hoá đơn (không bắt buộc)"
          top={<p className="lead">Hàng nhập từ bên ngoài vào <b>{kho.ten}</b>.</p>}
          onSubmit={(items, note, rid) => post({ loai_phieu: "NHAP_KHO_TONG", den_vi_tri: kho.id, items, ghi_chu: note }, rid)} />
      )}
      {tab === "xuat" && (
        <QuickEntry key="xuat" tone="nhap" sourceId={kho.id} limited={!kho.cho_phep_ton_am} actionLabel="Xuất sang khu" doneLabel="Đã xuất"
          blockedReason={dest ? null : "Chọn khu nhận hàng ở trên."}
          top={
            <div className="field">
              <span className="field-label">Khu nhận</span>
              <Chips label="Khu nhận" value={dest} onChange={setDest} options={locations.filter((l) => l.loai === "KHU_LAU" && l.dang_hoat_dong).map((l) => ({ value: l.id, label: l.ten }))} />
            </div>
          }
          onSubmit={(items, note, rid) => post({ loai_phieu: "XUAT_KHO_TONG_SANG_KHU", tu_vi_tri: kho.id, den_vi_tri: dest, items, ghi_chu: note }, rid)} />
      )}
      {tab === "sanh" && (
        <QuickEntry key="sanh" tone="ban" sourceId={kho.id} limited={!kho.cho_phep_ton_am} overAllowed actionLabel="Ghi bán" doneLabel="Đã bán"
          top={<p className="lead">Bán tại sảnh trừ thẳng vào tồn <b>{kho.ten}</b>.</p>}
          onSubmit={(items, note, rid) => post({ loai_phieu: "BAN_RA", tu_vi_tri: kho.id, items, ghi_chu: note }, rid)} />
      )}
      {tab === "ton" && <StockFilter locationId={kho.id} />}
      {tab === "den" && <DenHang />}
    </div>
  );
}

function StockFilter({ locationId }: { locationId: number }) {
  const [q, setQ] = useState("");
  const s = useLoad(() => rows("kho.stock", { location_id: locationId, include_zero: true }), [locationId]);
  const items = (s.data ?? []).filter((i) => !q || norm(i.ten_hang + i.ma_hang).includes(norm(q)));
  return (
    <section className="panel">
      <input className="input" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Lọc sản phẩm" aria-label="Lọc sản phẩm" />
      {s.loading ? <Empty>Đang tải…</Empty> : <StockList items={items} empty="Không có sản phẩm." />}
    </section>
  );
}

// ---------- Nhân viên đền hàng ----------
function DenHang() {
  const [message, setMessage] = useState<string | null>(null);
  const [status, setStatus] = useState<"cho" | "da">("cho");
  const [adding, setAdding] = useState(false);
  const list = useLoad(() => rows("denhang.list", { da_dong: status === "da" }), [status]);
  const settings = useLoad(() => call<Row>("settings.get"), []);
  const mucPhat = settings.data ? Number(settings.data.phat?.nhap_khong_bao ?? 10000) : null;
  const saveMucPhat = async (v: number | null) => {
    try {
      const r = await call<Row>("denhang.muc_phat", { so_tien: v ?? 0 });
      toast(r.nhap_khong_bao > 0 ? `Mức phạt nhập hàng không báo: ${money(r.nhap_khong_bao)} mỗi lần` : "Đã tắt phạt nhập hàng không báo");
      settings.reload();
    } catch (e) {
      toastError(e);
    }
  };
  const [items, setItems] = useState<Row[]>([]);
  useEffect(() => { if (list.data) setItems(list.data); }, [list.data]);
  const groups = useMemo(() => {
    // an area (khu) owes losses found there; the central warehouse's losses are owed by a person
    const m = new Map<string, { id: string; ten: string; ma: string; rows: Row[]; tien: number; thieuGia: number }>();
    for (const r of items) {
      const id = r.location_id ? `khu-${r.location_id}` : `nv-${r.employee_id}`;
      const g = m.get(id) ?? { id, ten: r.location_id ? r.khu_ten : r.ten_nv, ma: r.location_id ? "Khu đền hàng" : `Nhân viên ${r.ma_nv}`, rows: [] as Row[], tien: 0, thieuGia: 0 };
      g.rows.push(r);
      g.tien += Number(r.so_tien || 0);
      if (r.so_tien == null) g.thieuGia += 1;
      m.set(id, g);
    }
    return [...m.values()];
  }, [items]);
  const total = groups.reduce((s, g) => s + g.tien, 0);
  const update = async (r: Row, change: Row, msg?: string) => {
    try {
      const u = await call<Row>("denhang.update", { id: r.id, ...change });
      setItems((xs) => ("da_dong" in change ? xs.filter((x) => x.id !== r.id) : xs.map((x) => (x.id === r.id ? { ...x, ...u } : x))));
      if (msg) toast(msg);
    } catch (e) {
      toastError(e);
    }
  };
  const payAll = async (g: (typeof groups)[number]) => {
    for (const r of g.rows) await update(r, { da_dong: true });
    toast(`${g.ten} đã đóng ${money(g.tien) || "đủ"}`);
  };
  return (
    <div className="page-flow">
      <div className="dh-top">
        <Chips label="Trạng thái" value={status} onChange={setStatus} options={[{ value: "cho", label: "Chưa đóng tiền" }, { value: "da", label: "Đã đóng" }]} />
        <div className="row">
          {status === "cho" && groups.length > 0 && <button className="btn" onClick={() => setMessage(debtMessage(groups))}>Tạo thông báo nhóm</button>}
          <button className="btn btn-primary" onClick={() => setAdding(true)}>Thêm khoản đền</button>
        </div>
      </div>
      <div className="dh-phat">
        <span>Mức phạt khi khu trả hàng nhập không báo (mỗi lần, 0 = không phạt)</span>
        <MoneyInput value={mucPhat} disabled={mucPhat == null} onSave={saveMucPhat} label="Mức phạt nhập hàng không báo" />
      </div>
      {status === "cho" && items.length > 0 && (
        <p className="dh-total">Còn phải thu <b>{money(total)}</b> từ {groups.length} khu/nhân viên{groups.some((g) => g.thieuGia) && <span className="muted"> · có khoản chưa nhập tiền</span>}</p>
      )}
      {list.loading ? <Empty>Đang tải…</Empty> : groups.length === 0 ? (
        <Empty>{status === "cho" ? "Không còn khoản đền nào chưa đóng. Hàng thất thoát ở khu sẽ tự hiện ở đây (khu đền hàng)." : "Chưa có khoản nào đã đóng."}</Empty>
      ) : groups.map((g) => (
        <section key={g.id} className="panel dh-group">
          <header className="dh-head">
            <div><h2>{g.ten}</h2><small className="muted">{g.ma} · {g.rows.length} khoản</small></div>
            <b className="dh-sum">{money(g.tien) || "0 đ"}</b>
            {status === "cho" && <button className="btn btn-ghost" onClick={() => payAll(g)}>Đóng tất cả</button>}
          </header>
          {g.id.startsWith("khu-") && <AreaShare rows={g.rows} />}
          <ul className="dh-list">
            {g.rows.map((r) => (
              <li key={r.id} className="dh-row">
                {status === "cho" ? (
                  <label className="dh-check">
                    <input type="checkbox" onChange={() => update(r, { da_dong: true }, `Đã đóng: ${g.ten}${r.so_tien ? " " + money(r.so_tien) : ""}`)} />
                    <span>Đã đóng tiền</span>
                  </label>
                ) : (
                  <button className="btn btn-ghost" onClick={() => update(r, { da_dong: false }, "Đã chuyển lại vào chưa đóng")}>Bỏ đánh dấu</button>
                )}
                <div className="dh-what">
                  <b>{r.phat && <span className="tag-phat">Phạt</span>}{r.ten_hang ? `${r.ten_hang} × ${fmt(r.so_luong)} ${r.don_vi_tinh}` : r.noi_dung}</b>
                  <small className="muted">
                    {day(r.ngay)}{r.location_ten && !r.location_id && ` · ${r.location_ten}`}{r.nhan_vien_ca && ` · Nhân viên ca: ${r.nhan_vien_ca}`}{r.so_phieu && ` · ${r.so_phieu}`}{r.ten_hang && r.noi_dung && ` · ${r.noi_dung}`}
                    {r.dong_luc && ` · đóng ${new Date(r.dong_luc).toLocaleDateString("vi-VN")}`}
                  </small>
                </div>
                <MoneyInput value={r.so_tien} disabled={status !== "cho"} onSave={(v) => update(r, { so_tien: v })} />
              </li>
            ))}
          </ul>
        </section>
      ))}
      <ShareMessage text={message} onClose={() => setMessage(null)} />
      <AddCompensation open={adding} onClose={() => setAdding(false)} onAdded={() => { setAdding(false); setStatus("cho"); list.reload(); }} />
    </div>
  );
}

/** An area's debts, each shared evenly by the staff assigned to the area when it was booked. */
/** Each person's even share of an area's debts (by the staff assigned when each debt was booked). */
function shares(list: Row[]) {
  const per = new Map<number, { e: Row; tien: number }>();
  let unshared = 0, noStaff = false;
  for (const r of list) {
    const staff: Row[] = r.nguoi_chiu ?? [];
    if (!staff.length) { unshared += Number(r.so_tien || 0); noStaff = true; continue; }
    splitMoney(Number(r.so_tien || 0), staff.length).forEach((t, i) => {
      const x = per.get(staff[i].id) ?? { e: staff[i], tien: 0 };
      x.tien += t;
      per.set(staff[i].id, x);
    });
  }
  return { per, unshared, noStaff };
}

function AreaShare({ rows: list }: { rows: Row[] }) {
  const { per, unshared, noStaff } = shares(list);
  return (
    <div className="dh-share">
      {per.size > 0 && <span className="muted">Chia đều cho nhân viên trực khu khi phát sinh khoản đền:</span>}
      {per.size > 0 && <ul>{[...per.values()].map(({ e, tien }) => <li key={e.id}><b>{e.ten}</b> <span className="muted">{e.ma_nv}</span> · {money(tien)}</li>)}</ul>}
      {noStaff && <span className="muted">{unshared > 0 ? `${money(unshared)} chưa chia` : "Có khoản chưa chia"}: lúc ghi khoản đền khu chưa có nhân viên được phân.</span>}
    </div>
  );
}

type DebtGroup = { id: string; ten: string; rows: Row[]; tien: number; thieuGia: number };

/** Plain-text summary of unpaid debts, to paste into the staff chat group (Messenger, Zalo…). */
function debtMessage(groups: DebtGroup[]) {
  const total = groups.reduce((t, g) => t + g.tien, 0);
  const line = "━━━━━━━━━━━━━━━";
  const out = ["📢 THÔNG BÁO ĐỀN HÀNG", `🗓 ${weekday(today())}`, line];
  for (const g of groups) {
    const khu = g.id.startsWith("khu-");
    const phat = g.rows.filter((r) => r.phat).reduce((t, r) => t + Number(r.so_tien || 0), 0);
    out.push("", `${khu ? "🏬" : "👤"} ${(khu ? g.ten : `Nhân viên ${g.ten}`).toUpperCase()} · ${money(g.tien) || "0 đ"}`);
    if (phat) out.push(`   ⚠️ Gồm ${money(phat)} phạt nhập hàng không báo`);
    if (khu) {
      const { per, unshared, noStaff } = shares(g.rows);
      for (const { e, tien } of per.values()) out.push(`   👉 ${e.ten}: ${money(tien)}`);
      if (noStaff && unshared > 0) out.push(`   ❔ Chưa chia: ${money(unshared)}`);
    }
    if (g.thieuGia) out.push(`   ⏳ Còn ${g.thieuGia} khoản chưa chốt số tiền`);
  }
  out.push("", line, `💰 TỔNG CẦN ĐÓNG: ${money(total)}`, "🙏 Mọi người vui lòng đóng tiền cho thủ kho. Đóng rồi sẽ được gạch khỏi danh sách nhé!");
  return out.join("\n");
}

function ShareMessage({ text, onClose }: { text: string | null; onClose: () => void }) {
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text ?? "");
      toast("Đã sao chép. Mở nhóm Messenger và dán (Ctrl+V).");
      onClose();
    } catch {
      toast("Không sao chép tự động được. Hãy bôi đen đoạn tin rồi bấm Ctrl+C.", "err");
    }
  };
  return (
    <Sheet open={text != null} onClose={onClose} title="Thông báo đền hàng">
      <div className="confirm-body">
        <textarea className="input dh-msg" readOnly value={text ?? ""} aria-label="Nội dung thông báo" onFocus={(e) => e.currentTarget.select()} />
        <button className="btn btn-primary btn-xl" onClick={copy}>Sao chép thông báo</button>
      </div>
    </Sheet>
  );
}

const grouped = (digits: string) => (digits ? Number(digits).toLocaleString("vi-VN") : "");

function MoneyInput({ value, onSave, disabled, label = "Số tiền đền" }: { value: number | null; onSave: (v: number | null) => void; disabled: boolean; label?: string }) {
  const [v, setV] = useState(value == null ? "" : grouped(String(value)));
  useEffect(() => setV(value == null ? "" : grouped(String(value))), [value]);
  return (
    <label className="dh-money">
      <input className="input" inputMode="numeric" placeholder="Nhập số tiền" value={v} disabled={disabled} aria-label={label}
        onChange={(e) => setV(grouped(e.target.value.replace(/\D/g, "")))}
        onBlur={() => {
          const d = v.replace(/\D/g, "");
          const n = d ? Number(d) : null;
          if (n !== (value == null ? null : Number(value))) onSave(n);
        }}
        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()} />
      <span>đ</span>
    </label>
  );
}

function AddCompensation({ open, onClose, onAdded }: { open: boolean; onClose: () => void; onAdded: () => void }) {
  const { employees, locations } = useApp();
  const [f, setF] = useState({ who: "khu", id: "", noi_dung: "", so_tien: "" });
  useEffect(() => { if (open) setF({ who: "khu", id: "", noi_dung: "", so_tien: "" }); }, [open]);
  return (
    <Sheet open={open} onClose={onClose} title="Thêm khoản đền">
      <form className="form" onSubmit={async (e) => {
        e.preventDefault();
        try {
          const d = f.so_tien.replace(/\D/g, "");
          await call("denhang.add", { [f.who === "khu" ? "location_id" : "employee_id"]: Number(f.id), noi_dung: f.noi_dung.trim(), so_tien: d ? Number(d) : null });
          toast("Đã thêm khoản đền");
          onAdded();
        } catch (err) {
          toastError(err);
        }
      }}>
        <Chips label="Ai đền" value={f.who} onChange={(who) => setF({ ...f, who, id: "" })} options={[{ value: "khu", label: "Khu đền" }, { value: "nv", label: "Nhân viên đền" }]} />
        <Field label={f.who === "khu" ? "Khu" : "Nhân viên"}>
          <select className="input" required value={f.id} onChange={(e) => setF({ ...f, id: e.target.value })}>
            <option value="">{f.who === "khu" ? "Chọn khu" : "Chọn nhân viên"}</option>
            {f.who === "khu"
              ? locations.filter((l) => l.loai === "KHU_LAU" && l.dang_hoat_dong).map((l) => <option key={l.id} value={l.id}>{l.ten}</option>)
              : employees.filter((x) => x.dang_hoat_dong).map((x) => <option key={x.id} value={x.id}>{x.ma_nv} · {x.ten}</option>)}
          </select>
        </Field>
        <Field label="Nội dung">
          <input className="input" required value={f.noi_dung} placeholder="Ví dụ: làm vỡ 2 ly thuỷ tinh" onChange={(e) => setF({ ...f, noi_dung: e.target.value })} />
        </Field>
        <Field label="Số tiền (có thể nhập sau)">
          <input className="input" inputMode="numeric" value={f.so_tien} onChange={(e) => setF({ ...f, so_tien: grouped(e.target.value.replace(/\D/g, "")) })} />
        </Field>
        <button className="btn btn-primary btn-xl" type="submit">Thêm khoản đền</button>
      </form>
    </Sheet>
  );
}

// ================= Theo khu =================
export function KhuPage() {
  const { locations } = useApp();
  const locs = locations.filter((l) => l.dang_hoat_dong).sort((a, b) => (a.loai === b.loai ? a.ten.localeCompare(b.ten, "vi") : a.loai === "KHO_TONG" ? -1 : 1));
  const [id, setId] = useState<number | null>(null);
  const [mode, setMode] = useState("home");
  const [tick, setTick] = useState(0);
  const loc = locations.find((l) => l.id === id);
  const back = () => { setMode("home"); setTick((t) => t + 1); };
  const phat = useLoad(() => rows<Penalty>("denhang.phat"), [tick]);
  const fined = new Set((phat.data ?? []).map((p) => p.location_id));
  if (loc && mode !== "home") return <AreaMode khu={loc} mode={mode} onBack={back} />;
  return (
    <div className="page page-flow">
      <header className="page-head">
        <h1>Thao tác theo khu</h1>
        <p>Chọn khu để phân nhân viên, nhận hàng, bán, chuyển hoặc trả về kho tổng. Bán tại sảnh trừ thẳng tồn kho tổng.</p>
      </header>
      <PenaltyBanner items={phat.data} />
      <Chips label="Khu" value={id} onChange={setId} options={locs.map((l) => ({ value: l.id, label: l.loai === "KHO_TONG" ? "Sảnh (bán từ kho tổng)" : fined.has(l.id) ? `⚠ ${l.ten} · bị phạt` : l.ten }))} />
      {loc ? (
        <>
          {loc.loai === "KHU_LAU" && <AreaStaff key={`${loc.id}-${tick}`} khu={loc} />}
          <ActionGrid actions={loc.loai === "KHO_TONG" ? ["ban"] : ["ban", "nhap", "chuyen", "tra"]} onPick={setMode} />
          <LocationStock loc={loc} tick={tick} />
        </>
      ) : <Empty>Chọn một khu ở trên để bắt đầu.</Empty>}
    </div>
  );
}

/** Tick boxes to choose the employees of an area (staff rotate by day or week). */
function EmployeePicker({ value, onChange }: { value: number[]; onChange: (v: number[]) => void }) {
  const { employees } = useApp();
  return (
    <div className="chips" role="group" aria-label="Nhân viên phụ trách khu">
      {employees.filter((e) => e.dang_hoat_dong).map((e) => {
        const on = value.includes(e.id);
        return (
          <button key={e.id} type="button" role="checkbox" aria-checked={on} className={on ? "chip is-on" : "chip"}
            onClick={() => onChange(on ? value.filter((x) => x !== e.id) : [...value, e.id])}>
            {e.ten}<small>{e.ma_nv}</small>
          </button>
        );
      })}
    </div>
  );
}

/** Who works in an area (staff rotate by day or week). */
function AreaStaff({ khu }: { khu: Location }) {
  const { can, employees, reloadRefs } = useApp();
  const manage = can("ca.chot_khac");
  const assigned = employees.filter((e) => e.khu_id === khu.id).map((e) => e.id);
  const [pick, setPick] = useState<number[]>(assigned);
  const [busy, setBusy] = useState(false);
  const changed = pick.length !== assigned.length || pick.some((id) => !assigned.includes(id));
  const save = async () => {
    setBusy(true);
    try {
      await call("khu.nhan_vien", { khu_id: khu.id, employee_ids: pick });
      await reloadRefs();
      toast(`Đã phân nhân viên cho ${khu.ten}`);
    } catch (e) {
      toastError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <section className="panel">
      <h2>Nhân viên phụ trách khu</h2>
      {manage ? (
        <>
          <EmployeePicker value={pick} onChange={setPick} />
          {changed && <button className="btn btn-primary" disabled={busy} onClick={save}>Lưu phân khu ({pick.length} nhân viên)</button>}
          <p className="muted">Nhân viên chỉ bán, nhận, chuyển, trả được tại khu được phân. Đổi khu có hiệu lực ngay.</p>
        </>
      ) : <p>{employees.filter((e) => e.khu_id === khu.id).map((e) => e.ten).join(", ") || "Chưa phân"}</p>}
    </section>
  );
}

// ================= Luân chuyển =================
export function ChuyenPage() {
  const { locations } = useApp();
  const areas = locations.filter((l) => l.loai === "KHU_LAU" && l.dang_hoat_dong);
  const [from, setFrom] = useState<number | null>(null);
  const [to, setTo] = useState<number | null>(null);
  const src = locations.find((l) => l.id === from);
  return (
    <div className="page page-flow">
      <header className="page-head"><h1>Luân chuyển giữa các khu</h1></header>
      <div className="field">
        <span className="field-label">Từ khu</span>
        <Chips label="Từ khu" value={from} onChange={(v) => { setFrom(v); if (v === to) setTo(null); }} options={areas.map((l) => ({ value: l.id, label: l.ten }))} />
      </div>
      <div className="field">
        <span className="field-label">Tới khu</span>
        <Chips label="Tới khu" value={to} onChange={setTo} options={areas.map((l) => ({ value: l.id, label: l.ten, disabled: l.id === from }))} />
      </div>
      {from ? (
        <QuickEntry key={from} tone="chuyen" sourceId={from} limited={!src?.cho_phep_ton_am} overAllowed actionLabel="Chuyển hàng" doneLabel="Đã chuyển"
          blockedReason={to ? null : "Chọn khu nhận hàng."}
          onSubmit={(items, note, rid) => post({ loai_phieu: "LUAN_CHUYEN", tu_vi_tri: from, den_vi_tri: to, items, ghi_chu: note }, rid)} />
      ) : <Empty>Chọn khu chuyển đi để bắt đầu.</Empty>}
    </div>
  );
}

// ================= Điều chỉnh =================
const ADJ = [
  { value: "giam", label: "Giảm tồn" },
  { value: "tang", label: "Tăng tồn" },
  { value: "mat", label: "Ghi thất thoát" },
];

export function DieuChinhPage() {
  const { locations, employees } = useApp();
  const [locId, setLocId] = useState<number | null>(null);
  const [kind, setKind] = useState("giam");
  const [emp, setEmp] = useState("");
  const loc = locations.find((l) => l.id === locId);
  return (
    <div className="page page-flow">
      <header className="page-head">
        <h1>Điều chỉnh / thất thoát</h1>
        <p>Dùng để sửa sai thay cho việc sửa phiếu cũ. Mỗi phiếu bắt buộc có lý do.</p>
      </header>
      <div className="field">
        <span className="field-label">Vị trí</span>
        <Chips label="Vị trí" value={locId} onChange={setLocId} options={locations.filter((l) => l.dang_hoat_dong).map((l) => ({ value: l.id, label: l.ten }))} />
      </div>
      <div className="field">
        <span className="field-label">Loại</span>
        <Chips label="Loại điều chỉnh" value={kind} onChange={setKind} options={ADJ} />
      </div>
      {kind === "mat" && loc?.loai === "KHU_LAU" && <p className="lead">Thất thoát tại khu được ghi cho <b>{loc.ten}</b> đền hàng.</p>}
      {kind === "mat" && loc?.loai !== "KHU_LAU" && (
        <Field label="Nhân viên chịu trách nhiệm">
          <select className="input" value={emp} onChange={(e) => setEmp(e.target.value)}>
            <option value="">Chọn nhân viên</option>
            {employees.filter((e) => e.dang_hoat_dong).map((e) => <option key={e.id} value={e.id}>{e.ma_nv} · {e.ten}</option>)}
          </select>
        </Field>
      )}
      {locId ? (
        <QuickEntry key={`${locId}-${kind}`} tone={kind === "mat" ? "mat" : "chinh"} sourceId={locId} limited={kind !== "tang" && !loc?.cho_phep_ton_am}
          requireNote notePlaceholder="Lý do (bắt buộc)" actionLabel={kind === "mat" ? "Ghi thất thoát" : "Ghi điều chỉnh"} doneLabel="Đã ghi"
          blockedReason={kind === "mat" && loc?.loai !== "KHU_LAU" && !emp ? "Chọn nhân viên chịu trách nhiệm." : null}
          onSubmit={(items, note, rid) => post(
            kind === "mat"
              ? { loai_phieu: "THAT_THOAT", tu_vi_tri: locId, employee_id: loc?.loai === "KHU_LAU" ? null : Number(emp), items, ghi_chu: note }
              : { loai_phieu: "DIEU_CHINH", [kind === "tang" ? "den_vi_tri" : "tu_vi_tri"]: locId, items, ghi_chu: note },
            rid,
          )} />
      ) : <Empty>Chọn vị trí cần điều chỉnh.</Empty>}
    </div>
  );
}

// ================= Kiểm kê =================
export function KiemKePage() {
  const { locations, employees, products, user } = useApp();
  const [locId, setLocId] = useState<number | null>(null);
  const [emp, setEmp] = useState("");
  const [counts, setCounts] = useState<Map<number, number>>(new Map());
  const [busy, setBusy] = useState(false);
  const [tick, setTick] = useState(0);
  const stock = useLoad(() => (locId ? rows("kho.stock", { location_id: locId }) : Promise.resolve([])), [locId, tick]);
  const loc = locations.find((l) => l.id === locId);
  const isKhu = loc?.loai === "KHU_LAU";
  const [traKho, setTraKho] = useState<boolean | null>(null);
  const staff = employees.filter((e) => e.khu_id === locId).map((e) => e.ten).join(", ");
  // areas first: the end-of-day count is done area by area
  const places = locations.filter((l) => l.dang_hoat_dong).sort((a, b) => (a.loai === b.loai ? a.ten.localeCompare(b.ten, "vi") : a.loai === "KHU_LAU" ? -1 : 1));
  useEffect(() => {
    setCounts(new Map());
    setTraKho(null);
    setEmp(loc?.loai === "KHO_TONG" && user.employee_id ? String(user.employee_id) : "");
  }, [locId]); // eslint-disable-line react-hooks/exhaustive-deps
  const base = useMemo(() => toCountRows(stock.data, products), [stock.data, products]);
  const { thieu, thua } = countTotals(base, counts);
  const save = async () => {
    setBusy(true);
    try {
      const r = await call<Row>("kiemke.ghi", {
        location_id: locId,
        employee_id: !isKhu && emp ? Number(emp) : null,
        items: [...counts].map(([product_id, q]) => ({ product_id, so_luong_thuc_te: q })),
      });
      const lost = round3((r.reconciled as Row[]).reduce((s, x) => s + x.that_thoat, 0));
      toast(lost ? `Đã ghi kiểm kê. Thất thoát ${fmt(lost)} sản phẩm.` : "Đã ghi kiểm kê. Số liệu khớp.");
      setCounts(new Map());
      setTick((t) => t + 1);
    } catch (e) {
      toastError(e);
    } finally {
      setBusy(false);
    }
  };
  if (isKhu && traKho) {
    return <AreaReturn key={locId} khu={loc!} head={<ModeHead title="Đếm & nhận hàng về kho" tone="tra" where={loc!.ten} onBack={() => setLocId(null)} />}
      onDone={() => { setLocId(null); setTick((t) => t + 1); }} />;
  }
  return (
    <div className="page page-flow">
      <header className="page-head">
        <h1>Kiểm kê cuối ngày theo khu</h1>
        <p>{weekday(today())}. Cuối ngày kho đếm hàng từng khu trả về và nhập lại kho tổng, rồi kết ca trong mục Ca làm việc. Hàng thiếu ở khu được ghi cho khu đền hàng; ở kho tổng ghi cho nhân viên chịu trách nhiệm.</p>
      </header>
      <div className="field">
        <span className="field-label">Khu kiểm kê</span>
        <Chips label="Vị trí" value={locId} onChange={setLocId} options={places.map((l) => ({ value: l.id, label: l.ten }))} />
      </div>
      {isKhu && <p className="lead">Thiếu hàng sẽ ghi cho <b>{loc!.ten}</b> đền. Nhân viên phụ trách: <b>{staff || "chưa phân"}</b>.</p>}
      {isKhu && traKho === null && (
        <div className="row">
          <button className="btn btn-primary tone-tra" onClick={() => setTraKho(true)}>Đếm & nhận hết hàng về kho (cuối ngày)</button>
          <button className="btn" onClick={() => setTraKho(false)}>Chỉ kiểm kê, để hàng tại khu</button>
        </div>
      )}
      {locId && !isKhu && (
        <Field label="Nhân viên chịu trách nhiệm">
          <select className="input" value={emp} onChange={(e) => setEmp(e.target.value)}>
            <option value="">Chọn nhân viên</option>
            {employees.filter((e) => e.dang_hoat_dong).map((e) => <option key={e.id} value={e.id}>{e.ma_nv} · {e.ten}</option>)}
          </select>
        </Field>
      )}
      {!locId ? <Empty>Chọn kho hoặc khu để bắt đầu đếm.</Empty> : isKhu && traKho === null ? null : stock.loading ? <Empty>Đang tải…</Empty> : (
        <>
          <CountList rows={base} counts={counts} setCounts={setCounts} tone="chinh" untouched="Chưa đếm" />
          <div className="close-summary">
            <div><small>Đã đếm</small><b>{counts.size}/{base.length}</b></div>
            <div><small>Thiếu</small><b className={thieu ? "neg" : ""}>{fmt(thieu)}</b></div>
            <div><small>Thừa</small><b className={thua ? "pos" : ""}>{fmt(thua)}</b></div>
          </div>
          <button className="btn btn-primary btn-xl" disabled={!counts.size || busy} onClick={save}>{busy ? "Đang ghi…" : "Ghi kiểm kê"}</button>
        </>
      )}
    </div>
  );
}
