//! Catalog evidence for exact modal identities and recoverable list OCR.

use super::{CatalogSkill, GameCatalog, normalize_skill_name};
use crate::event_advisor::within_one_edit;

fn split_grade(norm: &str) -> (&str, Option<char>) {
    match norm.chars().next_back() {
        Some(c @ ('○' | '◎' | '×')) => (&norm[..norm.len() - c.len_utf8()], Some(c)),
        _ => (norm, None),
    }
}

/// Native and inheritable variants can share a title. A cost class can
/// distinguish them, but cannot decide between two peers in that class.
fn unique_in_class<'a>(
    peers: &[&'a CatalogSkill],
    expect_buyable: bool,
) -> Option<&'a CatalogSkill> {
    if let [only] = peers {
        return Some(only);
    }
    let mut matching = peers
        .iter()
        .copied()
        .filter(|s| (s.cost > 0) == expect_buyable);
    let first = matching.next()?;
    matching.next().is_none().then_some(first)
}

fn exclaims(title: &str) -> bool {
    title.trim_end().ends_with(['!', '！'])
}

/// Two skills for sale can share a title but for the final "！": 马力全开 is white and
/// 马力全开！ is gold. A learned skill may be one of them that was bought.
fn twin<'a>(peers: &[&'a CatalogSkill], expect_buyable: bool, title: &str) -> Option<&'a CatalogSkill> {
    let class = peers.iter().any(|s| (s.cost > 0) == expect_buyable);
    let mut same = peers.iter().copied().filter(|s| {
        ((s.cost > 0) == expect_buyable || !class && !expect_buyable) && exclaims(&s.name) == exclaims(title)
    });
    let first = same.next()?;
    same.next().is_none().then_some(first)
}

// General skill normalization drops ASCII periods and exclamation marks.
// Keep an ellipsis in the lookup key and distinguish a clipped final “…”
// from the complete “…!” while accepting either punctuation width and
// PP-OCRv4's middle-dot rendering (`·！`) of the 6-dot game ellipsis.
fn title_key(text: &str) -> String {
    let trimmed = text.trim();
    let dot_bang = trimmed.ends_with("·!")
        || trimmed.ends_with("·！")
        || trimmed.ends_with("・!")
        || trimmed.ends_with("・！")
        || trimmed.ends_with("•!")
        || trimmed.ends_with("•！");
    if !dot_bang
        && !trimmed.contains(['…', '⋯'])
        && !trimmed.contains("...")
        && !trimmed.contains("．．．")
    {
        return normalize_skill_name(trimmed);
    }
    let folded = trimmed
        .replace("...", "…")
        .replace("．．．", "…")
        .replace('⋯', "…")
        .replace("……", "…");
    let mut norm = normalize_skill_name(&folded);
    if dot_bang {
        norm.push_str("…!");
    } else if folded.ends_with("…!") || folded.ends_with("…！") {
        norm.push('!');
    }
    norm
}

impl GameCatalog {
    fn title_peers(&self, norm: &str) -> Vec<&CatalogSkill> {
        if norm.is_empty() { return Vec::new(); }
        self.skills
            .values()
            .filter(|s| title_key(&s.name) == norm)
            .collect()
    }

    /// Every exact normalized peer, without OCR repairs or cost-class preference.
    pub fn exact_skill_peers(&self, ocr: &str) -> Vec<&CatalogSkill> {
        self.title_peers(&title_key(ocr))
    }

    /// The printed title behind one read from a card. Only titles that differ in nothing
    /// but the "！" need more than the text, because the reader can lose that mark. The
    /// colour of the card decides then, and without it a "！" that was read. None when
    /// neither tells or both disagree.
    pub fn settled_title<'a>(&'a self, read: &'a str, gold: Option<bool>) -> Option<&'a str> {
        let mut twins = self.exact_skill_peers(read);
        twins.retain(|s| s.cost > 0);
        if twins.len() < 2 {
            return Some(read);
        }
        let marked = exclaims(read);
        twins.retain(|s| gold.map_or(marked, |gold| (s.rarity == 2) == gold) && (exclaims(&s.name) || !marked));
        match twins[..] {
            [only] => Some(&only.name),
            _ => None,
        }
    }

    /// A missing grade is not evidence of the lower tier. Only the visual
    /// reader can recover a dropped glyph; fuzzy text matching keeps the grade.
    pub fn find_skill_by_ocr(&self, ocr: &str, expect_buyable: bool) -> Option<&CatalogSkill> {
        let norm = title_key(ocr);
        let exact = self.title_peers(&norm);
        if !exact.is_empty() || norm.contains('…') || norm.is_empty() {
            return unique_in_class(&exact, expect_buyable).or_else(|| twin(&exact, expect_buyable, ocr));
        }

        // Grade-bearing rows require the exact stem and the measured grade.
        // Do not turn an unknown tier into an ungraded alias or a different
        // distance with the same suffix.
        if split_grade(&norm).1.is_some() {
            return None;
        }
        let repaired = uma_core::normalize_cn_skill_ocr(&norm);
        if repaired != norm {
            return unique_in_class(&self.title_peers(&repaired), expect_buyable);
        }
        if norm.chars().count() < 4 {
            return None;
        }
        let mut fuzzy = Vec::new();
        for skill in self.skills.values() {
            let name = normalize_skill_name(&skill.name);
            let (stem, grade) = split_grade(&name);
            if grade.is_some() {
                if stem == norm.trim_end_matches(['O', 'o', '0', '@']) {
                    return None;
                }
            } else if within_one_edit(&norm, stem) {
                fuzzy.push(skill);
            }
        }
        unique_in_class(&fuzzy, expect_buyable)
            .filter(|skill| !skill.conflicts_with_regional_alias(ocr.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_face_in_a_title_is_not_needed_and_no_other_title_changes() {
        let cat = crate::game_data::fixture::packaged_catalog();
        let find = |read| cat.find_skill_by_ocr(read, true).map(|s| s.id);
        // As read in recorded careers, then as printed.
        for read in ["神圣☆最后冲（°）刺！", "神圣☆最后冲（°）一刺！", "神圣☆最后冲（）刺！", "神圣☆最后冲（）一刺！", "神圣☆最后冲—(ﾟ∀ﾟ)—刺！"] {
            assert_eq!(find(read), Some(900_191), "{read}");
        }
        // The brackets are half of what tells these two apart.
        for (read, id) in [("诡计（前）", 200_771), ("诡汁（后）", 200_781), ("诡计（）", 0), ("最后冲刺", 200_512)] {
            assert_eq!(find(read), (id > 0).then_some(id), "{read}");
        }
        let mut names = std::collections::BTreeMap::<_, std::collections::BTreeSet<_>>::new();
        for skill in cat.skills.values() {
            let key = normalize_skill_name(&skill.name);
            assert_eq!(key.contains(['(', '—']), skill.name.contains(['（', '—']) && !skill.name.contains('∀'), "{key}");
            names.entry(key).or_default().insert(skill.name.as_str());
        }
        names.retain(|_, titles| titles.len() > 1);
        assert_eq!(names.into_values().flatten().collect::<Vec<_>>(), ["马力全开", "马力全开！"]);
    }
}
