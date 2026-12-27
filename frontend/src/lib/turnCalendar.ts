export const CAREER_TURNS = 78;

const YEARS = ["第一年", "第二年", "第三年"] as const;

/** Turn number (from 1) as the date the game shows. */
export function turnLabel(turn: number): string {
  if (turn > 72) return "决赛";
  const index = turn - 1;
  const month = Math.floor((index % 24) / 2) + 1;
  return `${YEARS[Math.floor(index / 24)]} ${month} 月${index % 2 === 0 ? "前半" : "后半"}`;
}
