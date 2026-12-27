import type { CatalogRace } from "../types/studio";

/** Turns (from 0) that take optional races, by year. The first year starts in late July. */
export const RACE_YEARS = [
  { label: "第一年", first: 13, last: 23 },
  { label: "第二年", first: 24, last: 47 },
  { label: "第三年", first: 48, last: 71 },
] as const;

/** Summer camp: early July to late August of the second and third year. */
export const isSummerCamp = (turn: number): boolean => turn >= 24 && turn % 24 >= 12 && turn % 24 <= 15;

export const cellDate = (turn: number): string =>
  `${Math.floor((turn % 24) / 2) + 1}月${turn % 2 === 0 ? "前" : "后"}`;

export type Schedule = Readonly<Record<string, number>>;

/** The race is never held on this day. The career starts anyway and passes it over. */
export const offDay = (race: CatalogRace, turn: number): boolean =>
  race.turns !== undefined && !race.turns.includes(turn);

export function racesByTurn(races: readonly CatalogRace[]): Map<number, CatalogRace[]> {
  const byTurn = new Map<number, CatalogRace[]>();
  for (const race of races) {
    for (const turn of race.turns ?? []) {
      const list = byTurn.get(turn);
      if (list) list.push(race);
      else byTurn.set(turn, [race]);
    }
  }
  return byTurn;
}

export interface RaceSet {
  label: string;
  surface: string;
  distances: readonly string[];
}

export const RACE_SETS: readonly RaceSet[] = [
  { label: "草地 英里和中距离", surface: "草地", distances: ["英里", "中距离"] },
  { label: "草地 中距离和长距离", surface: "草地", distances: ["中距离", "长距离"] },
  { label: "草地 短距离和英里", surface: "草地", distances: ["短距离", "英里"] },
  { label: "泥地", surface: "泥地", distances: ["短距离", "英里", "中距离", "长距离"] },
];

/** Every GⅠ of the set. When two share a date, the one asking for more fans wins. */
export function scheduleOf({ surface, distances }: RaceSet, races: readonly CatalogRace[]): Record<string, number> {
  const wanted = races.filter(
    (race) => race.grade === "GⅠ" && race.surface === surface && distances.includes(race.distance_type ?? ""),
  );
  const fans = (race: CatalogRace) => race.required_fans ?? 0;
  return Object.fromEntries(
    [...racesByTurn(wanted)].map(([turn, list]) => [
      turn,
      list.reduce((best, race) => (fans(race) > fans(best) ? race : best)).id,
    ]),
  );
}

export const scheduleToText = (schedule: Schedule): string =>
  `赛程 ${Object.entries(schedule)
    .map(([turn, id]) => `${turn}-${id}`)
    .join(" ")}`;

/** Reads a copied schedule and keeps only races that really run on their date. */
export function scheduleFromText(
  text: string,
  races: readonly CatalogRace[],
): { schedule: Record<string, number>; dropped: number } {
  const byTurn = racesByTurn(races);
  const pairs = [...text.matchAll(/(\d+)-(\d+)/g)].map(([, turn, id]) => [Number(turn), Number(id)] as const);
  const valid = pairs.filter(([turn, id]) => byTurn.get(turn)?.some((race) => race.id === id));
  return { schedule: Object.fromEntries(valid), dropped: pairs.length - valid.length };
}
