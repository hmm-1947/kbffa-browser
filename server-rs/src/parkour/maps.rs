use crate::world::World;

const PARKOUR_BIN: &[u8] = include_bytes!("../../../public/maps/parkour.bin");
pub const PARKOUR_JSON: &str = include_str!("../../../public/maps/parkour.json");
const PARKOUR_SHAPES: &str = include_str!("../../../public/maps/parkour-shapes.json");

pub struct ParkourMeta {
    pub spawn: (f64, f64, f64),
    pub palette: Vec<String>,
}

pub fn passable(state: &str) -> bool {
    let name = state.split('[').next().unwrap_or(state).trim_start_matches("minecraft:");
    const EXACT: &[&str] = &[
        "air", "light", "water", "lava", "bubble_column", "structure_void", "end_gateway", "fire", "soul_fire", "redstone_wire",
        "tripwire", "short_grass", "tall_grass", "fern", "large_fern", "dead_bush", "vine", "sugar_cane", "kelp", "kelp_plant",
        "seagrass", "tall_seagrass", "rail", "powered_rail", "detector_rail", "activator_rail", "lever", "torch", "wall_torch",
        "redstone_torch", "redstone_wall_torch", "soul_torch", "soul_wall_torch", "cobweb", "nether_portal", "end_portal",
        "weeping_vines", "weeping_vines_plant", "twisting_vines", "twisting_vines_plant", "warped_roots", "crimson_roots",
        "nether_sprouts", "warped_fungus", "crimson_fungus", "brown_mushroom", "red_mushroom", "wheat", "carrots", "potatoes",
        "beetroots", "sweet_berry_bush", "bamboo_sapling", "glow_lichen", "hanging_roots", "spore_blossom", "moving_piston",
        "dandelion", "poppy", "blue_orchid", "allium", "azure_bluet", "red_tulip", "orange_tulip", "white_tulip", "pink_tulip",
        "oxeye_daisy", "cornflower", "lily_of_the_valley", "wither_rose", "sunflower", "lilac", "rose_bush", "peony", "sea_pickle",
    ];
    EXACT.contains(&name)
        || name.ends_with("_sign")
        || name.ends_with("_banner")
        || name.ends_with("_pressure_plate")
        || name.ends_with("_button")
        || name.ends_with("_sapling")
        || name.ends_with("coral")
        || name.ends_with("coral_fan")
}

pub fn build_parkour() -> (World, ParkourMeta) {
    let v: serde_json::Value = serde_json::from_str(PARKOUR_JSON).expect("parkour.json");
    let min: Vec<i32> = v["min"].as_array().unwrap().iter().map(|n| n.as_i64().unwrap() as i32).collect();
    let size: Vec<i32> = v["size"].as_array().unwrap().iter().map(|n| n.as_i64().unwrap() as i32).collect();
    let palette: Vec<String> = v["palette"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
    let mut w = World::sized(size[0], size[1], size[2], -min[0], -min[1], -min[2]);
    w.solid = palette.iter().map(|s| !passable(s)).collect();
    let sh: serde_json::Value = serde_json::from_str(PARKOUR_SHAPES).expect("parkour-shapes.json");
    w.shapes = sh["boxes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| match e {
            serde_json::Value::Array(a) => {
                let n: Vec<f64> = a.iter().map(|v| v.as_f64().unwrap()).collect();
                n.chunks_exact(6).map(|c| [c[0], c[1], c[2], c[3], c[4], c[5]]).collect()
            }
            v if v.as_i64() == Some(1) => vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
            _ => Vec::new(),
        })
        .collect();
    w.flags = sh["flags"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u16).collect();
    // The original level 42 doorway is a one-block-wide passage. Its open
    // panel should not obstruct players crossing the narrow opening.
    for (y, half) in [(38, "lower"), (39, "upper")] {
        let state = format!("minecraft:iron_door[facing=east,half={half},hinge=right,open=true,powered=false]");
        if let Some(id) = palette.iter().position(|name| *name == state) {
            w.open_passages.insert((-114, y, 935), id as u16);
        }
    }
    let mut at = 0usize;
    for c in PARKOUR_BIN.chunks_exact(6) {
        let count = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize;
        let id = u16::from_le_bytes([c[4], c[5]]);
        w.data[at..at + count].fill(id);
        at += count;
    }
    let s = &v["spawn"];
    let spawn = (s["x"].as_f64().unwrap(), s["y"].as_f64().unwrap(), s["z"].as_f64().unwrap());
    (w, ParkourMeta { spawn, palette })
}
