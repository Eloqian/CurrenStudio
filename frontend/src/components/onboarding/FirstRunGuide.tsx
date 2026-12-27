import { useState } from "react";
import { CheckCircle2, CircleAlert } from "lucide-react";
import { checkComponents } from "../../lib/components";
import { useStudioStore } from "../../store/useStudioStore";
import { EmulatorPicker } from "../settings/EmulatorPicker";
import { Dialog } from "../ui/Primitives";

const STEPS = ["使用前须知", "连接模拟器", "检查组件"] as const;

function BeforeYouStart() {
  return (
    <ul className="flex flex-col gap-3 text-[13px] leading-relaxed list-disc pl-5" style={{ color: "var(--cs-ink)" }}>
      <li>
        <strong>免费开源。</strong>没有付费版，也没有内部版。如果你是花钱买来的，说明被骗了，请退款。
      </li>
      <li>
        <strong>有封号风险。</strong>
        自动操作可能违反游戏的用户协议，账号可能被处罚。没有办法保证安全，请自己决定要不要用。
      </li>
      <li>
        <strong>不花萝卜。</strong>遇到要花萝卜的窗口会取消，或者停下来等你。
      </li>
      <li>
        <strong>与游戏公司无关。</strong>这是玩家自己做的同人项目，不是官方工具。
      </li>
    </ul>
  );
}

function ComponentCheck() {
  const preflight = useStudioStore((s) => s.bootstrap?.preflight);
  if (!preflight) return null;
  const missing = checkComponents(preflight).filter((item) => !item.ok);
  if (missing.length === 0) {
    return (
      <p className="flex items-center gap-2 text-[13px] font-semibold" style={{ color: "var(--cs-mint-text)" }}>
        <CheckCircle2 className="w-4 h-4" />
        都准备好了，可以开始用了。
      </p>
    );
  }
  return (
    <ul className="flex flex-col gap-3">
      {missing.map((item) => (
        <li key={item.name} className="flex items-start gap-2.5 text-[13px] leading-relaxed">
          <CircleAlert className="w-4 h-4 shrink-0 mt-0.5" style={{ color: "var(--cs-gold)" }} />
          <div style={{ color: "var(--cs-ink-muted)" }}>
            <strong style={{ color: "var(--cs-ink)" }}>缺少{item.name}。</strong>
            {item.effect}
            {item.fix}
          </div>
        </li>
      ))}
    </ul>
  );
}

export function FirstRunGuide() {
  const finish = useStudioStore((s) => s.finishGuide);
  /** Opened again from the settings, it can be left at any step. */
  const seen = useStudioStore((s) => s.guideSeen);
  const [step, setStep] = useState(0);
  const last = step === STEPS.length - 1;

  return (
    <Dialog title={STEPS[step]!} note={`第 ${step + 1} 步，共 ${STEPS.length} 步`} wide onClose={seen ? finish : undefined}>
      <div className="min-h-[190px]">
        {step === 0 && <BeforeYouStart />}
        {step === 1 && <EmulatorPicker />}
        {step === 2 && <ComponentCheck />}
      </div>
      <div className="flex justify-between gap-2">
        <button type="button" onClick={() => setStep(step - 1)} className={`cs-btn cs-btn-ghost ${step === 0 ? "invisible" : ""}`}>
          上一步
        </button>
        <button type="button" autoFocus onClick={() => (last ? finish() : setStep(step + 1))} className="cs-btn cs-btn-primary">
          {step === 0 ? "我知道了，继续" : last ? "开始使用" : "下一步"}
        </button>
      </div>
    </Dialog>
  );
}
