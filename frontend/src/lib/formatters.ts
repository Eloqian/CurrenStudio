const OVERCAP_RANKS = ["UG", "UF", "UE", "UD", "UC", "UB", "UA", "US"] as const;
const RANK_FLOORS: readonly (readonly [number, string])[] = [
  [1150, "SS+"],
  [1100, "SS"],
  [1050, "S+"],
  [1000, "S"],
  [900, "A+"],
  [800, "A"],
  [700, "B+"],
  [600, "B"],
  [500, "C+"],
  [400, "C"],
];

/** The game's letter rank for a stat value. */
export function statRank(value: number): string {
  if (value >= 1200) {
    const tier = OVERCAP_RANKS[Math.min(OVERCAP_RANKS.length - 1, Math.floor((value - 1200) / 100))];
    const sub = value >= 2000 ? 9 : Math.floor((value % 100) / 10);
    return sub > 0 ? `${tier}${sub}` : tier;
  }
  return RANK_FLOORS.find(([floor]) => value >= floor)?.[1] ?? "D";
}

/** Clock time, with the date when it is not today. */
export function formatClock(ms: number): string {
  const at = new Date(ms);
  const time = at.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit", hour12: false });
  if (at.toDateString() === new Date().toDateString()) return time;
  return `${at.getMonth() + 1} 月 ${at.getDate()} 日 ${time}`;
}
