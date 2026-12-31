import { BrainCircuit } from "lucide-react";
import { actionTitle } from "../../lib/followAdvice";
import { useStudioStore } from "../../store/useStudioStore";
import { Card, SectionTitle } from "../ui/Primitives";

/** What the script chose this turn. */
export function AdviceCard() {
  const advice = useStudioStore((s) => s.snapshot.latest_ai_advice);
  const compared = useStudioStore((s) => s.snapshot.vision_parity?.solver_tier === "uaf_history_comparison");
  if (!advice) return null;
  return (
    <Card className="px-5 py-4">
      <SectionTitle
        icon={BrainCircuit}
        title="这回合的选择"
        subtitle={compared ? "本局记录不全，已按可能的情况推演" : undefined}
        action={
          <strong className="text-[20px] font-extrabold" style={{ color: "var(--cs-primary-text)" }}>
            {actionTitle(advice.action)}
          </strong>
        }
      />
    </Card>
  );
}
