// Báo cáo (4 tabs) and Lịch sử phiếu.
import { useMemo, useState } from "react";
import { call } from "@/lib/api";
import { TYPES, TYPE_ORDER, day, fmt, time, today } from "@/lib/kho";
import type { Row } from "@/types";
import { Chips, Empty, Tabs, rows, useApp, useLoad } from "@/ui";

export function BaoCaoPage() {
  const { can } = useApp();
  const tabs = [
    { value: "ton", label: "Tồn hiện tại" },
    { value: "ngay", label: "Nhập–xuất–bán" },
    ...(can("baocao.that_thoat") ? [{ value: "mat", label: "Thất thoát" }] : []),
    { value: "doichieu", label: "Đối chiếu" },
  ];
  const [tab, setTab] = useState("ton");
  return (
    <div className="page page-flow">
      <header className="page-head"><h1>Báo cáo</h1></header>
      <Tabs tabs={tabs} value={tab} onChange={setTab} />
      {tab === "ton" && <StockMatrix />}
      {tab === "ngay" && <Daily />}
      {tab === "mat" && <Losses />}
      {tab === "doichieu" && <Reconcile />}
    </div>
  );
}

function DateRange({ from, to, onChange }: { from: string; to: string; onChange: (f: string, t: string) => void }) {
  return (
    <div className="date-range">
      <label><span>Từ ngày</span><input className="input" type="date" value={from} max={to} onChange={(e) => onChange(e.target.value, to)} /></label>
      <label><span>Đến ngày</span><input className="input" type="date" value={to} min={from} onChange={(e) => onChange(from, e.target.value)} /></label>
      <div className="date-quick">
        <button className="chip" onClick={() => onChange(today(), today())}>Hôm nay</button>
        <button className="chip" onClick={() => onChange(today(1), today(1))}>Hôm qua</button>
        <button className="chip" onClick={() => onChange(today(6), today())}>7 ngày</button>
      </div>
    </div>
  );
}

function LocationChips({ value, onChange, allowAll }: { value: number | null; onChange: (v: number | null) => void; allowAll?: boolean }) {
  const { locations } = useApp();
  return (
    <Chips label="Vị trí" value={value} onChange={onChange}
      options={[...(allowAll ? [{ value: null, label: "Tất cả" }] : []), ...locations.filter((l) => l.dang_hoat_dong).map((l) => ({ value: l.id as number | null, label: l.ten }))]} />
  );
}

function StockMatrix() {
  const { locations } = useApp();
  const s = useLoad(() => rows("kho.stock", {}), []);
  const locs = locations.filter((l) => l.dang_hoat_dong);
  const products = useMemo(() => {
    const m = new Map<number, Row>();
    for (const r of s.data ?? []) {
      const p = m.get(r.product_id) ?? { ...r, by: {} as Record<number, number>, total: 0 };
      p.by[r.location_id] = r.so_luong_ton;
      p.total += r.so_luong_ton;
      m.set(r.product_id, p);
    }
    return [...m.values()].sort((a, b) => a.ten_hang.localeCompare(b.ten_hang, "vi"));
  }, [s.data]);
  if (s.loading) return <Empty>Đang tải…</Empty>;
  if (!products.length) return <Empty>Chưa có hàng tồn.</Empty>;
  return (
    <div className="table-wrap">
      <table className="table">
        <thead><tr><th>Sản phẩm</th>{locs.map((l) => <th key={l.id} className="num">{l.ten}</th>)}<th className="num">Tổng</th></tr></thead>
        <tbody>
          {products.map((p) => (
            <tr key={p.product_id}>
              <td>{p.ten_hang}<small className="muted"> {p.don_vi_tinh}</small></td>
              {locs.map((l) => <td key={l.id} className={`num ${(p.by[l.id] ?? 0) < 0 ? "neg" : ""}`}>{p.by[l.id] ? fmt(p.by[l.id]) : <span className="muted">·</span>}</td>)}
              <td className="num"><b>{fmt(p.total)}</b></td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Daily() {
  const [[from, to], setRange] = useState([today(), today()]);
  const [loc, setLoc] = useState<number | null>(null);
  const d = useLoad(() => rows("baocao.ngay", { from, to, location_id: loc }), [from, to, loc]);
  const days = useMemo(() => {
    const m = new Map<string, Map<number, Row>>();
    for (const r of d.data ?? []) {
      if (!m.has(r.ngay)) m.set(r.ngay, new Map());
      const byP = m.get(r.ngay)!;
      const p = byP.get(r.product_id) ?? { ten_hang: r.ten_hang, by: {} as Record<string, number> };
      p.by[r.loai_phieu] = (p.by[r.loai_phieu] ?? 0) + r.so_luong;
      byP.set(r.product_id, p);
    }
    return [...m];
  }, [d.data]);
  return (
    <>
      <DateRange from={from} to={to} onChange={(f, t) => setRange([f, t])} />
      <LocationChips value={loc} onChange={setLoc} allowAll />
      {d.loading ? <Empty>Đang tải…</Empty> : d.error ? <Empty>{d.error}</Empty> : days.length === 0 ? <Empty>Không có phát sinh trong khoảng ngày này.</Empty> : days.map(([ngay, byP]) => (
        <section key={ngay} className="panel">
          <h2>{new Date(ngay + "T00:00:00").toLocaleDateString("vi-VN", { weekday: "long", day: "2-digit", month: "2-digit", year: "numeric" })}</h2>
          <div className="table-wrap">
            <table className="table">
              <thead><tr><th>Sản phẩm</th>{TYPE_ORDER.map((t) => <th key={t} className={`num th-${TYPES[t].tone}`}>{TYPES[t].label}</th>)}</tr></thead>
              <tbody>
                {[...byP.entries()].map(([id, p]) => (
                  <tr key={id}><td>{p.ten_hang}</td>{TYPE_ORDER.map((t) => <td key={t} className="num">{p.by[t] ? fmt(p.by[t]) : <span className="muted">·</span>}</td>)}</tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      ))}
    </>
  );
}

const GROUPS = [
  { value: "khu", label: "Theo khu", key: (r: Row) => r.location_id, name: (r: Row) => r.location_ten },
  { value: "nv", label: "Theo nhân viên", key: (r: Row) => r.employee_id, name: (r: Row) => (r.ten_nv ? `${r.ten_nv} (${r.ma_nv})` : "Không gán nhân viên (khu chịu)") },
  { value: "ngay", label: "Theo ngày", key: (r: Row) => r.ngay, name: (r: Row) => day(r.ngay) },
];

function Losses() {
  const [[from, to], setRange] = useState([today(6), today()]);
  const [by, setBy] = useState("khu");
  const [open, setOpen] = useState<unknown>(null);
  const d = useLoad(() => rows("baocao.that_thoat", { from, to }), [from, to]);
  const g = GROUPS.find((x) => x.value === by)!;
  const groups = useMemo(() => {
    const m = new Map<unknown, { k: unknown; name: string; total: number; rows: Row[] }>();
    for (const r of d.data ?? []) {
      const k = g.key(r);
      const x = m.get(k) ?? { k, name: g.name(r), total: 0, rows: [] as Row[] };
      x.total += r.so_luong;
      x.rows.push(r);
      m.set(k, x);
    }
    return [...m.values()].sort((a, b) => b.total - a.total);
  }, [d.data, g]);
  const max = Math.max(1, ...groups.map((x) => x.total));
  return (
    <>
      <DateRange from={from} to={to} onChange={(f, t) => setRange([f, t])} />
      <Chips label="Gom nhóm" value={by} onChange={(v) => { setBy(v); setOpen(null); }} options={GROUPS} />
      {d.loading ? <Empty>Đang tải…</Empty> : groups.length === 0 ? <Empty>Không có thất thoát trong khoảng ngày này.</Empty> : (
        <ul className="loss-list">
          {groups.map((x) => (
            <li key={String(x.k)}>
              <button className="loss-row" onClick={() => setOpen(open === x.k ? null : x.k)} aria-expanded={open === x.k}>
                <span className="loss-name">{x.name}</span>
                <span className="loss-bar"><span style={{ width: `${(x.total / max) * 100}%` }} /></span>
                <b className="neg">{fmt(x.total)}</b>
              </button>
              {open === x.k && (
                <table className="table table-sub">
                  <tbody>
                    {x.rows.map((r, i) => (
                      <tr key={i}><td>{day(r.ngay)}</td><td>{by === "nv" ? r.location_ten : r.ten_nv ?? "—"}</td><td>{r.ten_hang}</td><td className="num">{fmt(r.so_luong)} {r.don_vi_tinh}</td></tr>
                    ))}
                  </tbody>
                </table>
              )}
            </li>
          ))}
        </ul>
      )}
    </>
  );
}

const MOVE_KEYS = ["ton_dau", "nhap", "xuat", "ban", "tra", "luan_chuyen_vao", "luan_chuyen_ra", "that_thoat", "dieu_chinh", "muon_tra"];

function Reconcile() {
  const { locations } = useApp();
  const [[from, to], setRange] = useState([today(), today()]);
  const [loc, setLoc] = useState<number | null>(locations.find((l) => l.loai === "KHU_LAU")?.id ?? locations[0]?.id ?? null);
  const d = useLoad(
    () => (loc ? rows("baocao.doi_chieu", { location_id: loc, from, to }).then((r) => r.filter((x) => x.kiem_ke || MOVE_KEYS.some((k) => x[k]))) : Promise.resolve([])),
    [from, to, loc],
  );
  return (
    <>
      <DateRange from={from} to={to} onChange={(f, t) => setRange([f, t])} />
      <LocationChips value={loc} onChange={setLoc} />
      <p className="lead formula">Tồn đầu + Nhập − Xuất − Bán − Trả ± Luân chuyển − Thất thoát ± Điều chỉnh ± Mượn/trả chi nhánh = Tồn lý thuyết</p>
      {d.loading ? <Empty>Đang tải…</Empty> : !d.data?.length ? <Empty>Không có phát sinh.</Empty> : (
        <div className="table-wrap">
          <table className="table table-recon">
            <thead>
              <tr>
                <th>Sản phẩm</th>
                {["Tồn đầu", "Nhập", "Xuất", "Bán", "Trả", "LC ±", "Thất thoát", "Điều chỉnh", "Mượn/trả ±", "Lý thuyết", "Kiểm kê: hệ thống → đếm"].map((h) => <th key={h} className="num">{h}</th>)}
              </tr>
            </thead>
            <tbody>
              {d.data.map((r) => (
                <tr key={r.product_id}>
                  <td>{r.ten_hang}</td>
                  <td className="num">{fmt(r.ton_dau)}</td>
                  <td className="num">{fmt(r.nhap)}</td>
                  <td className="num">{fmt(r.xuat)}</td>
                  <td className="num">{fmt(r.ban)}</td>
                  <td className="num">{fmt(r.tra)}</td>
                  <td className="num">{fmt(r.luan_chuyen_vao - r.luan_chuyen_ra)}</td>
                  <td className={`num ${r.that_thoat ? "neg" : ""}`}>{fmt(r.that_thoat)}</td>
                  <td className="num">{fmt(r.dieu_chinh)}</td>
                  <td className="num">{fmt(r.muon_tra)}</td>
                  <td className="num"><b>{fmt(r.ton_ly_thuyet)}</b></td>
                  <td className="num">
                    {r.kiem_ke ? (
                      <>
                        {fmt(r.kiem_ke.he_thong)} → {fmt(r.kiem_ke.thuc_te)}{" "}
                        <b className={r.kiem_ke.chenh_lech < 0 ? "neg" : r.kiem_ke.chenh_lech > 0 ? "pos" : ""}>({r.kiem_ke.chenh_lech > 0 ? "+" : ""}{fmt(r.kiem_ke.chenh_lech)})</b>
                      </>
                    ) : <span className="muted">chưa đếm</span>}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </>
  );
}

// ================= Lịch sử =================
export function LichSuPage() {
  const { user } = useApp();
  const [ngay, setNgay] = useState(today());
  const [type, setType] = useState("");
  const shift = useLoad(() => (user.role === "NHAN_VIEN" ? call<Row | null>("ca.current") : Promise.resolve(null)), []);
  const d = useLoad(
    () => (shift.loading ? Promise.resolve([]) : rows("lichsu.list", { ngay: shift.data ? null : ngay, loai_phieu: type || null, shift_id: shift.data?.id ?? null })),
    [ngay, type, shift.loading],
  );
  const vouchers = useMemo(() => {
    const m = new Map<string, Row>();
    for (const r of d.data ?? []) {
      const v = m.get(r.so_phieu) ?? { ...r, lines: [] as Row[] };
      v.lines.push(r);
      m.set(r.so_phieu, v);
    }
    return [...m.values()];
  }, [d.data]);
  return (
    <div className="page page-flow">
      <header className="page-head">
        <h1>Lịch sử phiếu</h1>
        <p>{shift.data ? "Các phiếu trong ca đang mở của bạn." : "Phiếu đã ghi không sửa được; sai sót được sửa bằng phiếu điều chỉnh."}</p>
      </header>
      {!shift.data && <input className="input input-date" type="date" value={ngay} onChange={(e) => setNgay(e.target.value)} aria-label="Ngày" />}
      <Chips label="Loại phiếu" value={type} onChange={setType} options={[{ value: "", label: "Tất cả" }, ...TYPE_ORDER.map((t) => ({ value: t, label: TYPES[t].label }))]} />
      {d.loading ? <Empty>Đang tải…</Empty> : d.error ? <Empty>{d.error}</Empty> : vouchers.length === 0 ? <Empty>Chưa có phiếu nào.</Empty> : (
        <ul className="voucher-list">
          {vouchers.map((v) => (
            <li key={v.so_phieu} className={`voucher tone-${TYPES[v.loai_phieu].tone}`}>
              <div className="voucher-head">
                <b>{TYPES[v.loai_phieu].label}</b>
                <span className="muted">{v.so_phieu} · {time(v.thoi_gian_tao)}</span>
              </div>
              <p className="voucher-route">
                {v.tu_ten || "Bên ngoài"} → {v.den_ten || (v.loai_phieu === "BAN_RA" ? "Khách" : v.loai_phieu === "THAT_THOAT" ? "Mất" : "Bên ngoài")}
                {v.ten_nv && <> · {v.ten_nv}</>}
              </p>
              <ul>
                {v.lines.map((l: Row) => <li key={l.id}><span>{l.ten_hang}</span><b>{fmt(l.so_luong)} <small>{l.don_vi_tinh}</small></b></li>)}
              </ul>
              {v.ghi_chu && <p className="muted">{v.ghi_chu}</p>}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
