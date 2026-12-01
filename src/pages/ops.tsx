// Day-to-day screens: Ca của tôi, Kho tổng (+ đền hàng), Theo khu, Luân chuyển, Kiểm kê, Điều chỉnh.
import { useEffect, useMemo, useState } from "react";
import { call } from "@/lib/api";
import { fmt, money, norm, time, day, round3, today, weekday } from "@/lib/kho";
import type { Location, Row } from "@/types";
import { ActionGrid, AreaMode, CountList, LocationStock, ModeHead, QuickEntry, countTotals, post, toCountRows } from "@/entry";
import { Chips, Empty, Field, Sheet, StockList, Tabs, khoTong, rows, toast, toastError, useApp, useLoad } from "@/ui";

// ================= Ca của tôi =================
export function CaPage() {
  const shift = useLoad(() => call<Row | null>("ca.current"), []);
  if (shift.loading && !shift.data) return <div className="page"><Empty>Đang tải ca làm việc…</Empty></div>;
  if (shift.error) return <div className="page"><Empty>{shift.error}</Empty></div>;
  return shift.data ? <InShift shift={shift.data} onClosed={shift.reload} /> : <OpenShift onOpened={shift.reload} />;
}

function OpenShift({ onOpened }: { onOpened: () => void }) {
  const { locations, user } = useApp();
  const areas = locations.filter((l) => l.loai === "KHU_LAU" && l.dang_hoat_dong);
  const kho = khoTong(locations);
  const [khu, setKhu] = useState<number | null>(null);
  if (!user.employee_id) return <div className="page"><Empty>Tài khoản này không gắn với nhân viên nên không mở ca được.</Empty></div>;
  const openEmpty = () => call("ca.open", { khu_id: khu, items: [] }).then(() => { toast("Đã mở ca"); onOpened(); }, toastError);
  return (
    <div className="page page-flow">
      <header className="page-head">
        <h1>Mở ca</h1>
        <p>Chọn khu bạn phụ trách, rồi chọn hàng nhận từ kho tổng. Có thể mở ca mà chưa nhận hàng.</p>
      </header>
      <Chips label="Khu phụ trách" value={khu} onChange={setKhu} options={areas.map((l) => ({ value: l.id, label: l.ten }))} />
      {areas.length === 0 && <Empty>Chưa có khu/lầu nào. Quản trị viên cần thêm khu trong Danh mục.</Empty>}
      {khu && (
        <QuickEntry tone="nhap" sourceId={kho.id} limited={!kho.cho_phep_ton_am} actionLabel="Mở ca và nhận hàng" doneLabel="Đã mở ca, nhận"
          top={
            <div className="hint-row">
              <span>Hàng lấy từ <b>kho tổng</b>. Số “Có” là tồn kho tổng hiện tại.</span>
              <button className="btn btn-ghost" onClick={openEmpty}>Mở ca, chưa nhận hàng</button>
            </div>
          }
          onSubmit={async (items, _note, rid) => {
            const r = await call<Row>("ca.open", { khu_id: khu, items, request_id: rid });
            setTimeout(onOpened, 50);
            return r.voucher;
          }} />
      )}
    </div>
  );
}

function InShift({ shift, onClosed }: { shift: Row; onClosed: () => void }) {
  const [mode, setMode] = useState("home");
  const [tick, setTick] = useState(0);
  const khu = shift.khu as Location;
  const back = () => { setMode("home"); setTick((t) => t + 1); };
  if (mode === "ketca") return <CloseShift shift={shift} head={<ModeHead title="Kết ca" tone="tra" where={khu.ten} onBack={back} />} onDone={onClosed} />;
  if (mode !== "home") return <AreaMode khu={khu} mode={mode} onBack={back} />;
  return (
    <div className="page page-flow">
      <ShiftBanner shift={shift} />
      <ActionGrid actions={["ban", "nhap", "chuyen", "tra"]} onPick={setMode}
        extra={
          <button className="action action-wide tone-ketca" onClick={() => setMode("ketca")}>
            <span className="action-label">Kết ca</span>
            <span className="action-desc">Đếm hàng còn lại, trả hết về kho tổng, khoá ca</span>
          </button>
        } />
      <ShiftStock shift={shift} tick={tick} />
    </div>
  );
}

const memberNames = (shift: Row) => (shift.members as Row[] | undefined)?.map((m) => m.ten).join(", ") ?? "";

/** Area, date, opening time and staff of an open shift; warns when it was opened on an earlier day. */
function ShiftBanner({ shift }: { shift: Row }) {
  return (
    <>
      <header className="shift-banner">
        <div>
          <p className="shift-label">Đang trong ca · {weekday(shift.ngay)}</p>
          <h1>{shift.khu.ten}</h1>
          <p className="shift-time">Nhân viên: {memberNames(shift)}</p>
        </div>
        <p className="shift-time">Mở lúc {time(shift.thoi_gian_bat_dau)}</p>
      </header>
      {shift.ngay < today() && <p className="warn">Ca này mở từ ngày {day(shift.ngay)} và chưa kết. Mỗi ngày nên kết ca trước khi mở ca mới.</p>}
    </>
  );
}

function ShiftStock({ shift, tick }: { shift: Row; tick: number }) {
  const d = useLoad(() => Promise.all([rows("kho.stock", { location_id: shift.khu_id }), rows("lichsu.list", { shift_id: shift.id })]), [tick]);
  const [stock, moves] = d.data ?? [[], []];
  const sum = (t: string) => round3(moves.filter((m) => m.loai_phieu === t).reduce((s, m) => s + m.so_luong, 0));
  return (
    <section className="panel">
      <div className="panel-head">
        <h2>Hàng đang có tại khu</h2>
        <p className="muted">Trong ca: nhận {fmt(sum("XUAT_KHO_TONG_SANG_KHU"))} · bán {fmt(sum("BAN_RA"))} · chuyển đi {fmt(sum("LUAN_CHUYEN"))} · trả {fmt(sum("TRA_VE_KHO_TONG"))}</p>
      </div>
      <StockList items={stock} empty="Khu chưa có hàng. Chạm “Nhận thêm” để lấy hàng từ kho tổng." />
    </section>
  );
}

function CloseShift({ shift, head, onDone }: { shift: Row; head: React.ReactNode; onDone: () => void }) {
  const { products } = useApp();
  const stock = useLoad(() => rows("kho.stock", { location_id: shift.khu_id }), []);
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
      setResult(await call<Row>("ca.close", { shift_id: shift.id, counts: [...counts].map(([product_id, q]) => ({ product_id, so_luong_thuc_te: q })) }));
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
        <header className="page-head"><h1>Đã kết ca</h1><p>Ca ngày {day(shift.ngay)} tại {shift.khu.ten} · mở lúc {time(shift.thoi_gian_bat_dau)}, kết lúc {time(new Date().toISOString())}. Hàng thực tế đã được trả về kho tổng.</p></header>
        <section className="panel">
          <h2>{lost.length ? `Hàng thiếu được ghi thất thoát (${shift.khu.ten} đền hàng)` : "Không có hàng thiếu"}</h2>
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
      <p className="lead">Đếm hàng còn lại tại khu. Chạm <b>Đủ</b> nếu khớp, hoặc chạm ô số để nhập số đếm. Dòng không đếm được tính là đủ.</p>
      {negatives > 0 && <p className="warn">Có {negatives} món đang âm do bán/chuyển vượt số đã nhận. Khi kết ca sẽ ghi phiếu điều chỉnh bù về 0 để quản lý kiểm tra.</p>}
      {stock.loading ? <Empty>Đang tải…</Empty> : <CountList rows={base} counts={counts} setCounts={setCounts} tone="tra" />}
      <div className="close-summary">
        <div><small>Thiếu</small><b className={thieu ? "neg" : ""}>{fmt(thieu)}</b></div>
        <div><small>Thừa</small><b className={thua ? "pos" : ""}>{fmt(thua)}</b></div>
        <div><small>Trả về kho tổng</small><b>{fmt(traVe)}</b></div>
      </div>
      <button className="btn btn-primary btn-xl tone-tra" onClick={() => setConfirm(true)}>Kết ca và trả hàng</button>
      <Sheet open={confirm} onClose={() => setConfirm(false)} title="Xác nhận kết ca" tone="tra">
        <div className="confirm-body">
          <p>Sau khi kết ca, phiếu trong ca sẽ bị khoá, không sửa được.</p>
          {thieu > 0 && <p className="warn">Thiếu {fmt(thieu)} sản phẩm sẽ được ghi thất thoát, {shift.khu.ten} đền hàng.</p>}
          <p>Trả về kho tổng: <b>{fmt(traVe)}</b> sản phẩm.</p>
          <button className="btn btn-primary btn-xl" disabled={busy} onClick={close}>{busy ? "Đang kết ca…" : "Kết ca"}</button>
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
  const [status, setStatus] = useState<"cho" | "da">("cho");
  const [adding, setAdding] = useState(false);
  const list = useLoad(() => rows("denhang.list", { da_dong: status === "da" }), [status]);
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
        <button className="btn btn-primary" onClick={() => setAdding(true)}>Thêm khoản đền</button>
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
                  <b>{r.ten_hang ? `${r.ten_hang} × ${fmt(r.so_luong)} ${r.don_vi_tinh}` : r.noi_dung}</b>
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
      <AddCompensation open={adding} onClose={() => setAdding(false)} onAdded={() => { setAdding(false); setStatus("cho"); list.reload(); }} />
    </div>
  );
}

const grouped = (digits: string) => (digits ? Number(digits).toLocaleString("vi-VN") : "");

function MoneyInput({ value, onSave, disabled }: { value: number | null; onSave: (v: number | null) => void; disabled: boolean }) {
  const [v, setV] = useState(value == null ? "" : grouped(String(value)));
  useEffect(() => setV(value == null ? "" : grouped(String(value))), [value]);
  return (
    <label className="dh-money">
      <input className="input" inputMode="numeric" placeholder="Nhập số tiền" value={v} disabled={disabled} aria-label="Số tiền đền"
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
  const [closing, setClosing] = useState<Row | null>(null);
  const [tick, setTick] = useState(0);
  const loc = locations.find((l) => l.id === id);
  const back = () => { setMode("home"); setClosing(null); setTick((t) => t + 1); };
  if (loc && closing) return <CloseShift shift={closing} head={<ModeHead title="Kết ca" tone="tra" where={loc.ten} onBack={back} />} onDone={back} />;
  if (loc && mode !== "home") return <AreaMode khu={loc} mode={mode} onBack={back} />;
  return (
    <div className="page page-flow">
      <header className="page-head">
        <h1>Thao tác theo khu</h1>
        <p>Chọn khu để xếp nhân viên vào ca, nhận hàng, bán, chuyển hoặc trả về kho tổng. Bán tại sảnh trừ thẳng tồn kho tổng.</p>
      </header>
      <Chips label="Khu" value={id} onChange={setId} options={locs.map((l) => ({ value: l.id, label: l.loai === "KHO_TONG" ? "Sảnh (bán từ kho tổng)" : l.ten }))} />
      {loc ? (
        <>
          {loc.loai === "KHU_LAU" && <AreaShift key={`${loc.id}-${tick}`} khu={loc} onClose={setClosing} />}
          <ActionGrid actions={loc.loai === "KHO_TONG" ? ["ban"] : ["ban", "nhap", "chuyen", "tra"]} onPick={setMode} />
          <LocationStock loc={loc} tick={tick} />
          {loc.loai === "KHU_LAU" && <ShiftHistory khuId={loc.id} tick={tick} />}
        </>
      ) : <Empty>Chọn một khu ở trên để bắt đầu.</Empty>}
    </div>
  );
}

/** Tick boxes to choose the employees of a shift (staff rotate by day or week). */
function EmployeePicker({ value, onChange }: { value: number[]; onChange: (v: number[]) => void }) {
  const { employees } = useApp();
  return (
    <div className="chips" role="group" aria-label="Nhân viên trong ca">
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

function AreaShift({ khu, onClose }: { khu: Location; onClose: (shift: Row) => void }) {
  const { can } = useApp();
  const manage = can("ca.chot_khac");
  const shift = useLoad(() => call<Row | null>("ca.khu", { khu_id: khu.id }), [khu.id]);
  const [pick, setPick] = useState<number[]>([]);
  const [editing, setEditing] = useState(false);
  const [busy, setBusy] = useState(false);
  const s = shift.data;
  const run = async (f: () => Promise<unknown>, msg: string) => {
    setBusy(true);
    try {
      await f();
      toast(msg);
      setEditing(false);
      shift.reload();
    } catch (e) {
      toastError(e);
    } finally {
      setBusy(false);
    }
  };
  if (shift.loading && !s) return <section className="panel"><Empty>Đang tải ca…</Empty></section>;
  if (!s) {
    return (
      <section className="panel">
        <div className="panel-head">
          <h2>Ca hôm nay · {weekday(today())}</h2>
          <p className="muted">{khu.ten} chưa có ca đang mở.{manage ? " Chọn nhân viên làm ca rồi bấm Mở ca." : ""}</p>
        </div>
        {manage && (
          <>
            <EmployeePicker value={pick} onChange={setPick} />
            <button className="btn btn-primary" disabled={!pick.length || busy}
              onClick={() => run(() => call("ca.open", { khu_id: khu.id, employee_ids: pick }), `Đã mở ca tại ${khu.ten}`)}>
              Mở ca ({pick.length} nhân viên)
            </button>
          </>
        )}
      </section>
    );
  }
  return (
    <section className="panel">
      <div className="panel-head">
        <h2>Ca đang mở · {weekday(s.ngay)}</h2>
        <p className="muted">Mở lúc {time(s.thoi_gian_bat_dau)} · Nhân viên: <b>{memberNames(s)}</b></p>
        {s.ngay < today() && <p className="warn">Ca này mở từ ngày {day(s.ngay)} và chưa kết.</p>}
      </div>
      {manage && (
        <div className="row">
          <button className="btn" onClick={() => { setPick((s.members as Row[]).map((m) => m.id)); setEditing(true); }}>Đổi nhân viên trong ca</button>
          <button className="btn btn-primary tone-ketca" onClick={() => onClose(s)}>Kết ca</button>
        </div>
      )}
      <Sheet open={editing} onClose={() => setEditing(false)} title={`Nhân viên ca · ${khu.ten}`}>
        <div className="confirm-body">
          <p className="muted">Chọn những người đang làm ca này. Nhân viên đang ở ca khác phải được kết ca hoặc bỏ khỏi ca đó trước.</p>
          <EmployeePicker value={pick} onChange={setPick} />
          <button className="btn btn-primary btn-xl" disabled={!pick.length || busy}
            onClick={() => run(() => call("ca.thanh_vien", { shift_id: s.id, employee_ids: pick }), "Đã cập nhật nhân viên trong ca")}>
            Lưu
          </button>
        </div>
      </Sheet>
    </section>
  );
}

/** Shifts of the last 14 days: date, staff, opened / closed time. */
function ShiftHistory({ khuId, tick }: { khuId: number; tick: number }) {
  const list = useLoad(() => rows("ca.list", { khu_id: khuId, from: today(13), to: today() }), [khuId, tick]);
  return (
    <section className="panel">
      <h2>Lịch sử ca (14 ngày)</h2>
      {list.loading ? <Empty>Đang tải…</Empty> : !list.data?.length ? <Empty>Chưa có ca nào.</Empty> : (
        <div className="table-wrap">
          <table className="table">
            <thead><tr><th>Nhân viên</th><th>Ngày</th><th>Mở ca</th><th>Kết ca</th></tr></thead>
            <tbody>
              {list.data.map((r) => (
                <tr key={r.id}>
                  <td>{memberNames(r)}</td>
                  <td>{day(r.ngay)}</td>
                  <td>{time(r.thoi_gian_bat_dau)}</td>
                  <td>{r.thoi_gian_ket_thuc ? `${time(r.thoi_gian_ket_thuc)} · ${new Date(r.thoi_gian_ket_thuc).toLocaleDateString("vi-VN")}` : <b className="pos">Đang mở</b>}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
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
  const shiftsToday = useLoad(() => (isKhu ? rows("ca.list", { khu_id: locId, from: today(), to: today() }) : Promise.resolve([])), [locId]);
  const staffToday = [...new Set((shiftsToday.data ?? []).flatMap((s) => (s.members as Row[]).map((m) => m.ten)))].join(", ");
  // areas first: the end-of-day count is done area by area
  const places = locations.filter((l) => l.dang_hoat_dong).sort((a, b) => (a.loai === b.loai ? a.ten.localeCompare(b.ten, "vi") : a.loai === "KHU_LAU" ? -1 : 1));
  useEffect(() => {
    setCounts(new Map());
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
  return (
    <div className="page page-flow">
      <header className="page-head">
        <h1>Kiểm kê cuối ngày theo khu</h1>
        <p>{weekday(today())}. Chỉ những dòng đã đếm mới được ghi. Hàng thiếu ở khu được ghi cho khu đền hàng; ở kho tổng ghi cho nhân viên chịu trách nhiệm.</p>
      </header>
      <div className="field">
        <span className="field-label">Khu kiểm kê</span>
        <Chips label="Vị trí" value={locId} onChange={setLocId} options={places.map((l) => ({ value: l.id, label: l.ten }))} />
      </div>
      {isKhu && <p className="lead">Thiếu hàng sẽ ghi cho <b>{loc!.ten}</b> đền. Nhân viên làm ca hôm nay: <b>{staffToday || "chưa có ca"}</b>.</p>}
      {locId && !isKhu && (
        <Field label="Nhân viên chịu trách nhiệm">
          <select className="input" value={emp} onChange={(e) => setEmp(e.target.value)}>
            <option value="">Chọn nhân viên</option>
            {employees.filter((e) => e.dang_hoat_dong).map((e) => <option key={e.id} value={e.id}>{e.ma_nv} · {e.ten}</option>)}
          </select>
        </Field>
      )}
      {!locId ? <Empty>Chọn kho hoặc khu để bắt đầu đếm.</Empty> : stock.loading ? <Empty>Đang tải…</Empty> : (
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
