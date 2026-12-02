// Mượn – trả hàng với các chi nhánh khác. The branch's balance is what it owes us:
// positive = we lent and they still owe us, negative = we borrowed and still owe them.
import { useState } from "react";
import { fmt } from "@/lib/kho";
import { QuickEntry, post } from "@/entry";
import { Chips, Empty, Tabs, khoTong, rows, useApp, useLoad } from "@/ui";

const KINDS = [
  { value: "MUON_VAO", label: "Mượn hàng", tone: "nhap", inbound: true, action: "Ghi mượn", done: "Đã mượn", lead: "Hàng mượn của chi nhánh khác, cộng vào kho tổng." },
  { value: "TRA_MUON", label: "Trả hàng mượn", tone: "tra", inbound: false, action: "Ghi trả", done: "Đã trả", lead: "Trả lại hàng đã mượn, trừ kho tổng." },
  { value: "CHO_MUON", label: "Cho mượn", tone: "chuyen", inbound: false, action: "Ghi cho mượn", done: "Đã cho mượn", lead: "Cho chi nhánh khác mượn hàng từ kho tổng." },
  { value: "NHAN_TRA", label: "Nhận trả", tone: "nhap", inbound: true, action: "Ghi nhận trả", done: "Đã nhận", lead: "Chi nhánh khác trả lại hàng đã mượn, cộng vào kho tổng." },
];

export function MuonTraPage() {
  const { branches, locations, can } = useApp();
  const kinds = KINDS.filter((x) => can(`phieu.${x.value}`));
  const kho = khoTong(locations);
  const active = branches.filter((b) => b.dang_hoat_dong);
  const [tab, setTab] = useState(kinds[0]?.value ?? "no");
  const [branch, setBranch] = useState<number | null>(active[0]?.id ?? null);
  const k = kinds.find((x) => x.value === tab);
  const name = active.find((b) => b.id === branch)?.ten ?? "";
  return (
    <div className="page page-flow">
      <header className="page-head">
        <h1>Mượn – trả hàng giữa chi nhánh</h1>
        <p>Ghi lại hàng mượn và cho mượn với các chi nhánh khác; tab “Công nợ hàng” cho biết còn nợ bao nhiêu.</p>
      </header>
      {active.length === 0 ? (
        <Empty>Chưa có chi nhánh nào. Quản trị viên thêm trong Danh mục → Chi nhánh khác.</Empty>
      ) : (
        <>
          <div className="field">
            <span className="field-label">Chi nhánh</span>
            <Chips label="Chi nhánh" value={branch} onChange={setBranch} options={active.map((b) => ({ value: b.id, label: b.ten }))} />
          </div>
          <Tabs tabs={[...kinds.map((x) => ({ value: x.value, label: x.label })), { value: "no", label: "Công nợ hàng" }]} value={tab} onChange={setTab} />
          {k && branch && (
            <QuickEntry key={`${tab}-${branch}`} tone={k.tone} sourceId={k.inbound ? null : kho.id} limited={!kho.cho_phep_ton_am}
              actionLabel={k.action} doneLabel={k.done} notePlaceholder="Ghi chú (người giao/nhận, số chứng từ…)"
              top={<p className="lead">{k.lead} Chi nhánh: <b>{name}</b>.</p>}
              onSubmit={(items, note, rid) => post({
                loai_phieu: k.value,
                tu_vi_tri: k.inbound ? branch : kho.id,
                den_vi_tri: k.inbound ? kho.id : branch,
                items,
                ghi_chu: note,
              }, rid)} />
          )}
          {tab === "no" && <Debts />}
        </>
      )}
    </div>
  );
}

function Debts() {
  const { branches } = useApp();
  const d = useLoad(() => Promise.all(branches.map((b) => rows("kho.stock", { location_id: b.id }).then((r) => ({ b, r })))), [branches]);
  if (d.loading) return <Empty>Đang tải…</Empty>;
  const list = (d.data ?? []).filter((x) => x.r.length);
  if (!list.length) return <Empty>Không còn nợ hàng với chi nhánh nào.</Empty>;
  return (
    <>
      {list.map(({ b, r }) => (
        <section key={b.id} className="panel">
          <h2>{b.ten}</h2>
          <ul className="stock-list">
            {r.map((x) => (
              <li key={x.product_id}>
                <span>{x.ten_hang} <small className="muted">{x.so_luong_ton > 0 ? "họ đang nợ mình" : "mình đang nợ họ"}</small></span>
                <b className={x.so_luong_ton > 0 ? "pos" : "neg"}>{fmt(Math.abs(x.so_luong_ton))} <small>{x.don_vi_tinh}</small></b>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </>
  );
}
