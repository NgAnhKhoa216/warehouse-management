// Product-tile voucher entry with the yellow "Phiếu đang lập" slip, the count list used by
// Kết ca / Kiểm kê, and the coloured action tiles of a shift/area.
import { useEffect, useMemo, useRef, useState } from "react";
import { call } from "@/lib/api";
import { day, fmt, money, norm, round3 } from "@/lib/kho";
import type { Line, Location, Product, Row } from "@/types";
import { Chips, Empty, QtySheet, Sheet, StockList, khoTong, rows, toast, toastError, useApp, useLoad } from "@/ui";

type Posted = { so_phieu?: string; phat?: { so_tien: number; hang: string; phieu_bo_sung: string } } | null | undefined;

export function QuickEntry({ tone, sourceId, limited = true, overAllowed = false, overWarning, actionLabel, doneLabel, onSubmit, top, blockedReason, notePlaceholder, requireNote }: {
  tone: string;
  sourceId?: number | null;
  limited?: boolean;
  overAllowed?: boolean;
  /** Shown on the slip while some line exceeds the stock. */
  overWarning?: string;
  actionLabel: string;
  doneLabel: string;
  onSubmit: (items: Line[], note: string, requestId: string) => Promise<Posted>;
  top?: React.ReactNode;
  blockedReason?: string | null;
  notePlaceholder?: string;
  requireNote?: boolean;
}) {
  const { products } = useApp();
  const [search, setSearch] = useState("");
  const [lines, setLines] = useState<Line[]>([]);
  const [picking, setPicking] = useState<Product | null>(null);
  const [slipOpen, setSlipOpen] = useState(false);
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [stock, setStock] = useState<Map<number, number>>(new Map());
  const requestId = useRef(crypto.randomUUID());

  const loadStock = () => {
    if (!sourceId) return setStock(new Map());
    rows("kho.stock", { location_id: sourceId, include_zero: true })
      .then((r) => setStock(new Map(r.map((s) => [s.product_id, s.so_luong_ton]))))
      .catch(toastError);
  };
  useEffect(loadStock, [sourceId]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => setLines([]), [sourceId]);

  const picked = useMemo(() => new Map(lines.map((l) => [l.product_id, l.so_luong])), [lines]);
  const list = useMemo(() => {
    const q = norm(search.trim());
    return products
      .filter((p) => p.dang_hoat_dong && (!q || norm(p.ten_hang).includes(q) || norm(p.ma_hang).includes(q)))
      .sort((a, b) => {
        if (sourceId) {
          const x = (stock.get(a.id) ?? 0) > 0, y = (stock.get(b.id) ?? 0) > 0;
          if (x !== y) return x ? -1 : 1;
        }
        return a.ten_hang.localeCompare(b.ten_hang, "vi");
      });
  }, [products, search, stock, sourceId]);
  const total = round3(lines.reduce((s, l) => s + l.so_luong, 0));
  const product = (id: number) => products.find((p) => p.id === id)!;
  const limitOf = (id: number) => (sourceId && limited ? stock.get(id) ?? 0 : null);
  const setLine = (id: number, q: number) => setLines((ls) => {
    const rest = ls.filter((l) => l.product_id !== id);
    return q > 0 ? [...rest, { product_id: id, so_luong: q }] : rest;
  });

  const onSearchKey = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key !== "Enter") return;
    const exact = products.find((p) => p.dang_hoat_dong && norm(p.ma_hang) === norm(search.trim())) ?? (list.length === 1 ? list[0] : null);
    if (exact) {
      e.preventDefault();
      e.currentTarget.blur();
      setPicking(exact);
    }
  };

  const submit = async () => {
    if (requireNote && !note.trim()) return toast("Vui lòng ghi lý do", "err");
    setBusy(true);
    try {
      const r = await onSubmit(lines, note.trim(), requestId.current);
      requestId.current = crypto.randomUUID();
      toast(`${doneLabel} ${lines.length} mặt hàng${r?.so_phieu ? ` · ${r.so_phieu}` : ""}`);
      if (r?.phat) toast(`${r.phat.so_tien > 0 ? `Khu bị phạt ${money(r.phat.so_tien)} vì nhập hàng không báo` : "Nhập hàng không báo"} (${r.phat.hang}). Đã tự lập phiếu bổ sung ${r.phat.phieu_bo_sung}.`, "err");
      setLines([]);
      setNote("");
      setSlipOpen(false);
      setSearch("");
      loadStock();
    } catch (e) {
      toastError(e);
    } finally {
      setBusy(false);
    }
  };

  const slip = (
    <div className="slip-body">
      {lines.length === 0 ? <Empty>Chạm vào sản phẩm để thêm vào phiếu.</Empty> : (
        <ul className="slip-lines">
          {lines.map((l) => {
            const p = product(l.product_id);
            return (
              <li key={l.product_id}>
                <button className="slip-line" onClick={() => setPicking(p)}>
                  <span className="slip-name">{p.ten_hang}</span>
                  <span className="slip-qty">
                    {fmt(l.so_luong)} <small>{p.don_vi_tinh}</small>
                    {sourceId && limited && l.so_luong > (stock.get(l.product_id) ?? 0) && <em className="slip-over">vượt tồn</em>}
                  </span>
                </button>
                <button className="icon-btn" aria-label={`Bỏ ${p.ten_hang}`} onClick={() => setLine(l.product_id, 0)}>✕</button>
              </li>
            );
          })}
        </ul>
      )}
      {(notePlaceholder || requireNote) && (
        <input className="input" value={note} onChange={(e) => setNote(e.target.value)} placeholder={notePlaceholder || "Ghi chú"} aria-label="Ghi chú" />
      )}
      {overWarning && lines.some((l) => l.so_luong > (stock.get(l.product_id) ?? 0)) && <p className="warn penalty-note">{overWarning}</p>}
      {blockedReason && <p className="warn">{blockedReason}</p>}
      <button className="btn btn-primary btn-xl" disabled={!lines.length || busy || !!blockedReason} onClick={submit}>
        {busy ? "Đang ghi…" : `${actionLabel}${lines.length ? ` (${lines.length})` : ""}`}
      </button>
    </div>
  );

  return (
    <div className={`qe tone-${tone}`}>
      <div className="qe-main">
        {top}
        <div className="search">
          <input className="input input-search" type="search" value={search} onChange={(e) => setSearch(e.target.value)} onKeyDown={onSearchKey}
            placeholder="Tìm tên hoặc mã hàng (gõ không dấu được)" aria-label="Tìm sản phẩm" />
        </div>
        {list.length === 0 && <Empty>Không có sản phẩm khớp “{search}”.</Empty>}
        <div className="pgrid">
          {list.map((p) => {
            const ton = stock.get(p.id) ?? 0;
            const out = !!sourceId && limited && ton <= 0;
            const blocked = out && !overAllowed;
            const q = picked.get(p.id);
            return (
              <button key={p.id} className={`ptile ${out ? "is-out" : ""} ${q ? "is-picked" : ""}`}
                onClick={() => (blocked ? toast(`${p.ten_hang} đã hết tại đây`, "err") : setPicking(p))}>
                <span className="ptile-name">{p.ten_hang}</span>
                <span className="ptile-foot">
                  <span className="ptile-code">{p.ma_hang}</span>
                  {!!sourceId && <span className="ptile-stock">{ton < 0 ? `Âm ${fmt(-ton)}` : out ? "Hết" : `Có ${fmt(ton)}`}</span>}
                </span>
                {q && <span className="ptile-badge">{fmt(q)}</span>}
              </button>
            );
          })}
        </div>
      </div>
      <aside className="qe-slip" aria-label="Phiếu đang lập">
        <h3>Phiếu đang lập</h3>
        {slip}
      </aside>
      <button className="slip-bar" onClick={() => setSlipOpen(true)} disabled={!lines.length}>
        <span>{lines.length ? `${lines.length} mặt hàng · ${fmt(total)}` : "Phiếu trống"}</span>
        <b>Xem phiếu</b>
      </button>
      <Sheet open={slipOpen} onClose={() => setSlipOpen(false)} title="Phiếu đang lập" tone={tone}>{slip}</Sheet>
      <QtySheet product={picking} tone={tone} initial={picking ? picked.get(picking.id) : null}
        ton={picking && sourceId ? stock.get(picking.id) ?? 0 : null} limit={picking ? limitOf(picking.id) : null} soft={overAllowed}
        actionLabel={picking && picked.has(picking.id) ? "Cập nhật số lượng" : "Thêm vào phiếu"}
        onClose={() => setPicking(null)} onSubmit={(q) => { setLine(picking!.id, q); setPicking(null); }} />
    </div>
  );
}

/** Posts one voucher through the backend. */
export const post = (v: Row, requestId: string) => call<Row>("kho.post", { ...v, request_id: requestId });

// ---------- action tiles and per-area modes ----------
export const ACTIONS: Record<string, { tone: string; label: string; desc: string; title: string }> = {
  ban: { tone: "ban", label: "Bán hàng", desc: "Trừ tồn tại khu", title: "Bán hàng" },
  nhap: { tone: "nhap", label: "Nhận thêm", desc: "Lấy từ kho tổng", title: "Nhận thêm từ kho tổng" },
  chuyen: { tone: "chuyen", label: "Chuyển khu", desc: "Đưa hàng sang khu khác", title: "Chuyển sang khu khác" },
  tra: { tone: "tra", label: "Trả về kho", desc: "Trả bớt hàng về kho tổng", title: "Trả về kho tổng" },
};

export function ModeHead({ title, tone, where, onBack }: { title: string; tone: string; where: string; onBack: () => void }) {
  return (
    <header className={`mode-head tone-${tone}`}>
      <button className="btn btn-ghost" onClick={onBack}>‹ Quay lại</button>
      <h1>{title}</h1>
      <span className="mode-where">{where}</span>
    </header>
  );
}

export function ActionGrid({ actions, onPick, extra }: { actions: string[]; onPick: (a: string) => void; extra?: React.ReactNode }) {
  return (
    <div className="action-grid">
      {actions.map((a) => (
        <button key={a} className={`action tone-${ACTIONS[a].tone}`} onClick={() => onPick(a)}>
          <span className="action-label">{ACTIONS[a].label}</span>
          <span className="action-desc">{ACTIONS[a].desc}</span>
        </button>
      ))}
      {extra}
    </div>
  );
}

export function AreaMode({ khu, mode, onBack }: { khu: Location; mode: string; onBack: () => void }) {
  const { locations } = useApp();
  const kho = khoTong(locations);
  const [dest, setDest] = useState<number | null>(null);
  const limited = !khu.cho_phep_ton_am;
  const settings = useLoad(() => call<Row>("settings.get"), []);
  const PHAT = Number(settings.data?.phat?.nhap_khong_bao ?? 10000);
  const fine = PHAT > 0 ? `khu bị phạt ${money(PHAT)}` : "khu được ghi nhận nhập không báo";
  const m = {
    ban: { sourceId: khu.id, limited, over: true, actionLabel: "Ghi bán", doneLabel: "Đã bán",
      submit: (items: Line[], note: string, rid: string) => post({ loai_phieu: "BAN_RA", tu_vi_tri: khu.id, items, ghi_chu: note }, rid) },
    nhap: { sourceId: kho.id, limited: !kho.cho_phep_ton_am, actionLabel: "Nhận hàng", doneLabel: "Đã nhận",
      submit: (items: Line[], note: string, rid: string) => post({ loai_phieu: "XUAT_KHO_TONG_SANG_KHU", tu_vi_tri: kho.id, den_vi_tri: khu.id, items, ghi_chu: note || "Nhập thêm cho khu" }, rid) },
    chuyen: { sourceId: khu.id, limited, over: true, actionLabel: "Chuyển hàng", doneLabel: "Đã chuyển", blocked: dest ? null : "Chọn khu nhận hàng ở trên.",
      top: (
        <div className="field">
          <span className="field-label">Chuyển tới</span>
          <Chips label="Khu nhận" value={dest} onChange={setDest}
            options={locations.filter((l) => l.loai === "KHU_LAU" && l.dang_hoat_dong && l.id !== khu.id).map((l) => ({ value: l.id, label: l.ten }))} />
        </div>
      ),
      submit: (items: Line[], note: string, rid: string) => post({ loai_phieu: "LUAN_CHUYEN", tu_vi_tri: khu.id, den_vi_tri: dest, items, ghi_chu: note }, rid) },
    tra: { sourceId: khu.id, limited: true, over: true, actionLabel: "Trả về kho tổng", doneLabel: "Đã trả",
      overWarning: `Có món trả nhiều hơn tồn của khu: khu đã nhập hàng mà không báo. Khi trả, phần thiếu được tự lập phiếu nhập bổ sung${PHAT > 0 ? ` và khu bị phạt ${money(PHAT)} (một lần cho phiếu này)` : ""}.`,
      top: <p className="lead">Hàng trả sẽ cộng vào <b>{kho.ten}</b>. Dùng “Tất cả” trên bàn phím để trả hết một món. Quên báo nhập vẫn chọn món “Hết” để trả được, nhưng {fine}.</p>,
      submit: (items: Line[], note: string, rid: string) => post({ loai_phieu: "TRA_VE_KHO_TONG", tu_vi_tri: khu.id, den_vi_tri: kho.id, items, ghi_chu: note || "Trả hàng về kho tổng", nhap_khong_bao: true }, rid) },
  }[mode] as { sourceId: number; limited: boolean; over?: boolean; overWarning?: string; actionLabel: string; doneLabel: string; blocked?: string | null; top?: React.ReactNode; submit: (i: Line[], n: string, r: string) => Promise<Row> };
  const a = ACTIONS[mode];
  return (
    <div className="page">
      <ModeHead title={a.title} tone={a.tone} where={khu.ten} onBack={onBack} />
      <QuickEntry key={`${khu.id}-${mode}`} tone={a.tone} sourceId={m.sourceId} limited={m.limited} overAllowed={!!m.over} overWarning={m.overWarning}
        actionLabel={m.actionLabel} doneLabel={m.doneLabel} blockedReason={m.blocked} top={m.top} onSubmit={m.submit} />
    </div>
  );
}

export type Penalty = { location_id: number; khu_ten: string; so_lan: number; so_tien: number; khoan: { id: number; ngay: string; noi_dung: string; so_tien: number | null }[] };

/** Red warning of an area's unpaid fines; it stays until each fine is ticked paid in Khu đền hàng. */
export function PenaltyBanner({ items }: { items: Penalty[] | null }) {
  if (!items?.length) return null;
  return (
    <section className="penalty" role="alert">
      {items.map((p) => (
        <div key={p.location_id}>
          <h2>{p.khu_ten}: phạt {money(p.so_tien)} chưa đóng</h2>
          <p>{p.so_lan} lần nhập hàng không báo, phát hiện khi trả hàng về kho. Cảnh báo này còn đến khi tick “Đã đóng tiền” trong Khu đền hàng.</p>
          <ul>{p.khoan.map((k) => <li key={k.id}>{day(k.ngay)} · {k.noi_dung}</li>)}</ul>
        </div>
      ))}
    </section>
  );
}

/** Stock panel of one location. */
export function LocationStock({ loc, tick, title, extra }: { loc: Location; tick: number; title?: string; extra?: React.ReactNode }) {
  const s = useLoad(() => rows("kho.stock", { location_id: loc.id }), [loc.id, tick]);
  return (
    <section className="panel">
      <div className="panel-head">
        <h2>{title ?? `Hàng đang có tại ${loc.loai === "KHO_TONG" ? "kho tổng" : loc.ten}`}</h2>
        {extra}
      </div>
      {s.loading ? <Empty>Đang tải…</Empty> : <StockList items={s.data ?? []} empty="Chưa có hàng. Chạm “Nhận thêm” để lấy hàng từ kho tổng." />}
    </section>
  );
}

// ---------- counting ----------
export type CountRow = { product: Product; he_thong: number };

export function CountList({ rows: base, counts, setCounts, tone, untouched = "đủ" }: {
  rows: CountRow[];
  counts: Map<number, number>;
  setCounts: (f: (m: Map<number, number>) => Map<number, number>) => void;
  tone: string;
  untouched?: string;
}) {
  const { products } = useApp();
  const [editing, setEditing] = useState<CountRow | null>(null);
  const [search, setSearch] = useState("");
  const set = (id: number, q: number) => setCounts((m) => new Map(m).set(id, q));
  const all = useMemo(() => {
    const extra = products.filter((p) => counts.has(p.id) && !base.some((r) => r.product.id === p.id)).map((p) => ({ product: p, he_thong: 0 }));
    return [...base, ...extra];
  }, [base, products, counts]);
  const matches = search.trim()
    ? products.filter((p) => p.dang_hoat_dong && !all.some((r) => r.product.id === p.id) && (norm(p.ten_hang).includes(norm(search)) || norm(p.ma_hang).includes(norm(search)))).slice(0, 6)
    : [];
  return (
    <div className="count-list">
      {all.length === 0 && <Empty>Không có hàng tồn ở đây.</Empty>}
      <ul>
        {all.map(({ product: p, he_thong }) => {
          const counted = counts.has(p.id);
          const val = counted ? counts.get(p.id)! : null;
          const diff = counted ? round3(val! - he_thong) : 0;
          return (
            <li key={p.id} className={`count-row ${counted ? "is-counted" : ""}`}>
              <div className="count-name">
                <b>{p.ten_hang}</b>
                <small>Hệ thống: {fmt(he_thong)} {p.don_vi_tinh}</small>
              </div>
              {!counted && <button className="btn btn-ghost" onClick={() => set(p.id, Math.max(0, he_thong))} aria-label={`${p.ten_hang} đủ`}>Đủ</button>}
              <button className="count-val" onClick={() => setEditing({ product: p, he_thong })}>{counted ? fmt(val) : <span className="muted">Đếm</span>}</button>
              <span className={`diff ${diff < 0 ? "is-neg" : diff > 0 ? "is-pos" : ""}`}>
                {counted ? (diff === 0 ? "Khớp" : diff < 0 ? `Thiếu ${fmt(-diff)}` : `Thừa ${fmt(diff)}`) : he_thong < 0 ? `Âm ${fmt(-he_thong)}, sẽ bù` : untouched}
              </span>
            </li>
          );
        })}
      </ul>
      <div className="count-add">
        <input className="input" value={search} onChange={(e) => setSearch(e.target.value)} placeholder="Thêm sản phẩm đếm được nhưng chưa có trong danh sách" aria-label="Thêm sản phẩm" />
        {matches.map((p) => (
          <button key={p.id} className="chip" onClick={() => { setSearch(""); setEditing({ product: p, he_thong: 0 }); }}>{p.ten_hang}</button>
        ))}
      </div>
      <QtySheet product={editing?.product ?? null} tone={tone} allowZero initial={editing && counts.has(editing.product.id) ? counts.get(editing.product.id) : null}
        ton={editing?.he_thong} actionLabel="Lưu số đếm" onClose={() => setEditing(null)}
        onSubmit={(q) => { set(editing!.product.id, q); setEditing(null); }} />
    </div>
  );
}

export function countTotals(base: CountRow[], counts: Map<number, number>) {
  let thieu = 0, thua = 0;
  const sys = new Map(base.map((r) => [r.product.id, r.he_thong]));
  for (const [id, q] of counts) {
    const d = q - (sys.get(id) ?? 0);
    if (d < 0) thieu -= d;
    else thua += d;
  }
  return { thieu: round3(thieu), thua: round3(thua) };
}

export const toCountRows = (stock: Row[] | null, products: Product[]): CountRow[] =>
  (stock ?? []).map((s) => ({ product: products.find((p) => p.id === s.product_id)!, he_thong: s.so_luong_ton })).filter((r) => r.product);
