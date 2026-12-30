import type { PreflightReport } from "../types/studio";

export interface ComponentCheck {
  name: string;
  ok: boolean;
  /** What stops working without it. */
  effect: string;
  fix: string;
  /** What cannot start without it. */
  needed: "always" | "career" | "ai_career" | "skills";
}

const REINSTALL = "这个组件随卡莲一起安装，可能被杀毒软件删除了。请先恢复文件，再运行一次安装程序。";

export function checkComponents(p: PreflightReport): ComponentCheck[] {
  const checks: ComponentCheck[] = [
    {
      name: "VC++ 运行库",
      ok: p.msvc_crt_loadable,
      effect: "没有装或者版本太旧，文字识别和 AI 都启动不了，不能开始。",
      fix: "到 https://aka.ms/vc14/vc_redist.x64.exe 下载并安装，然后重启卡莲。",
      needed: "always",
    },
    {
      name: "AI 运行组件",
      ok: p.ort_dll_found,
      effect: "文字识别和 AI 模型都用不了，不能开始。",
      fix: REINSTALL,
      needed: "always",
    },
    {
      name: "文字识别",
      ok: p.ocr_models_found,
      effect: "没有启动，读不了游戏里的文字和数字，不能开始。",
      fix: REINSTALL,
      needed: "always",
    },
    {
      name: "画面识别数据",
      ok: p.scene_signatures_found && p.support_signatures_found,
      effect: "认不出游戏页面和协助卡。",
      fix: REINSTALL,
      needed: "always",
    },
    {
      name: "养成 AI 模型",
      ok: p.uaf_model_found,
      effect: "不能开始养成，跟随时也没有训练建议。",
      fix: REINSTALL,
      needed: "ai_career",
    },
    {
      name: "养成技能数据",
      ok: p.skill_models_found,
      effect: "不能自动选技能。",
      fix: REINSTALL,
      needed: "skills",
    },
    {
      name: "游戏数据",
      ok: p.game_data_found,
      effect: "不能搜索角色和协助卡，不能买技能，养成跑不下去。",
      fix: REINSTALL,
      needed: "career",
    },
  ];
  // Without the runtime the parts after it fail as well. Installing it is the one thing to do.
  return p.msvc_crt_loadable ? checks : checks.slice(0, 1);
}
