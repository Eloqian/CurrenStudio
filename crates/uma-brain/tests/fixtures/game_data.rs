use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;
use uma_brain::{GameCatalog, game_data::{GameData, TABLES}};

pub fn packaged_catalog() -> &'static GameCatalog {
    static CATALOG: OnceLock<GameCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/game_data");
        let files: BTreeMap<_, _> = TABLES.iter().map(|(_, name)| {
            (name.to_string(), std::fs::read(dir.join(name)).unwrap())
        }).collect();
        GameData::decode(&files).unwrap().catalog
    })
}
