import { useMemo } from "react";
import type { CatalogShopSkill } from "../types/studio";
import { factorName } from "./factorScore";
import { useWholeCatalog } from "./useCatalog";

/** Finds the skill of a name, for its icon. ○ and ◎ look the same, so a white factor finds its skill too. */
export function useSkillByName(): (name: string) => CatalogShopSkill | undefined {
  const { items } = useWholeCatalog("shop_skills");
  const byName = useMemo(() => {
    const found = new Map<string, CatalogShopSkill>();
    for (const skill of items ?? []) if (!found.has(factorName(skill.name))) found.set(factorName(skill.name), skill);
    return found;
  }, [items]);
  return (name) => byName.get(factorName(name));
}
