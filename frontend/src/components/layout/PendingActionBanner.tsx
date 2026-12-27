import { useState } from "react";
import { consumableLabel } from "../../lib/labels";
import type { UserError } from "../../lib/messages";
import { useStudioStore } from "../../store/useStudioStore";
import type { PendingTxResolution } from "../../types/studio";
import { Notice } from "../ui/Primitives";

const EVIDENCE: Record<PendingTxResolution, string> = {
  confirmed_completed: "user confirmed in the app: applied in game",
  confirmed_not_applied: "user confirmed in the app: not applied in game",
};

/**
 * A spend was tapped (or was about to be) and its result was never seen.
 * The engine stays locked for that kind of spend until the user says what happened.
 */
export function PendingActionBanner() {
  const tx = useStudioStore((s) => s.snapshot.active_consumable);
  const owner = useStudioStore((s) => s.snapshot.active_consumable_instance_id);
  const ownerUnverified = useStudioStore((s) => s.snapshot.active_consumable_unverified_endpoint);
  const capture = useStudioStore((s) => s.snapshot.capture);
  const runState = useStudioStore((s) => s.snapshot.run_status.state);
  const resolve = useStudioStore((s) => s.resolvePendingTransaction);
  const stop = useStudioStore((s) => s.stop);
  const [accountId, setAccountId] = useState("");
  const [instanceId, setInstanceId] = useState("");
  const [error, setError] = useState<UserError | null>(null);
  const [busy, setBusy] = useState(false);

  // While running, a dispatched spend is normally settled by the engine within a few frames.
  if (!tx || tx.state === "reconciled" || runState === "running") return null;

  const target = ownerUnverified ? instanceId.trim() : (owner ?? capture.instance_id ?? "");
  const submit = async (outcome: PendingTxResolution) => {
    setBusy(true);
    // A finished session does not take the answer, a stopped one does.
    if (runState === "complete" && !(await stop())) {
      setBusy(false);
      return;
    }
    setError(
      await resolve({
        tx_id: tx.tx_id,
        action_key: tx.action_key,
        instance_id: target,
        account_id: accountId.trim() || undefined,
        outcome,
        evidence: EVIDENCE[outcome],
      }),
    );
    setBusy(false);
  };

  return (
    <Notice tone="danger">
      <p className="text-[13px] font-bold">
        有一步操作需要你确认：{consumableLabel(tx.kind)}
      </p>
      <p className="mt-0.5">
        脚本{tx.state === "dispatched" ? "已经点了" : "可能点了"}
        ，但没看到结果，所以停下来等你。请到游戏里看一眼这一步有没有生效，再选下面的按钮。选完只是记录，不会重新点击。
      </p>
      {!capture.connected && <p className="mt-1 font-bold">请先在“设置”里连接当时用的模拟器。</p>}
      {ownerUnverified && (
        <label className="mt-2 flex flex-wrap items-center gap-2">
          没法确认这一步是在哪个模拟器上做的，请填当时的模拟器编号（当前连接的是 {capture.instance_id ?? "无"}）
          <input value={instanceId} onChange={(e) => setInstanceId(e.target.value)} className="cs-input py-1" />
        </label>
      )}
      {error && (
        <>
          <p className="mt-2 font-bold">{error.text}</p>
          <label className="mt-1 flex flex-wrap items-center gap-2">
            如果上面提示要账号，请填游戏里的训练员 ID
            <input value={accountId} onChange={(e) => setAccountId(e.target.value)} className="cs-input py-1" />
          </label>
          {error.detail && (
            <details className="mt-1 text-[11px]">
              <summary className="cursor-pointer">查看详情</summary>
              <code>{error.detail}</code>
            </details>
          )}
        </>
      )}
      <div className="mt-2.5 flex flex-wrap gap-2">
        <button
          type="button"
          disabled={busy || !capture.connected || !target}
          onClick={() => void submit("confirmed_completed")}
          className="cs-btn cs-btn-secondary py-1.5"
        >
          已经生效
        </button>
        <button
          type="button"
          disabled={busy || !capture.connected || !target}
          onClick={() => void submit("confirmed_not_applied")}
          className="cs-btn cs-btn-secondary py-1.5"
        >
          没有生效
        </button>
      </div>
    </Notice>
  );
}
