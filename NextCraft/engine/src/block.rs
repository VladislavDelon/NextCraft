//! Реестр блоков NextCraft. Цвета — процедурные, без ассетов Minecraft.

/// Идентификаторы блоков (u8). 0 — всегда воздух.
pub mod ids {
    pub const AIR: u8 = 0;
    pub const GRASS: u8 = 1;
    pub const DIRT: u8 = 2;
    pub const STONE: u8 = 3;
    pub const SAND: u8 = 4;
    pub const LOG: u8 = 5;
    pub const LEAVES: u8 = 6;
    pub const PLANKS: u8 = 7;
    pub const SNOW: u8 = 8;
    pub const BEDROCK: u8 = 9;
    pub const COUNT: usize = 10;
}

pub const AIR: u8 = ids::AIR;

/// Твёрдый ли блок (участвует в коллизиях и затеняет соседние грани).
pub fn is_solid(id: u8) -> bool {
    id != ids::AIR
}

/// Цвета граней: (top, side, bottom) в sRGB 0..1.
/// Верхняя/боковая/нижняя раскраска даёт читаемый « minecraft-like » вид.
const fn rgb(r: f32, g: f32, b: f32) -> [f32; 3] {
    [r, g, b]
}

pub struct BlockDef {
    pub name: &'static str,
    pub top: [f32; 3],
    pub side: [f32; 3],
    pub bottom: [f32; 3],
    /// Можно ли разрушить (bedrock — нет).
    pub breakable: bool,
}

pub const BLOCKS: [BlockDef; ids::COUNT] = [
    // 0 air — не используется
    BlockDef { name: "air", top: rgb(0.0, 0.0, 0.0), side: rgb(0.0, 0.0, 0.0), bottom: rgb(0.0, 0.0, 0.0), breakable: false },
    BlockDef { name: "grass",  top: rgb(0.42, 0.72, 0.29), side: rgb(0.55, 0.42, 0.28), bottom: rgb(0.55, 0.42, 0.28), breakable: true },
    BlockDef { name: "dirt",   top: rgb(0.55, 0.42, 0.28), side: rgb(0.55, 0.42, 0.28), bottom: rgb(0.55, 0.42, 0.28), breakable: true },
    BlockDef { name: "stone",  top: rgb(0.52, 0.52, 0.55), side: rgb(0.52, 0.52, 0.55), bottom: rgb(0.52, 0.52, 0.55), breakable: true },
    BlockDef { name: "sand",   top: rgb(0.86, 0.80, 0.55), side: rgb(0.86, 0.80, 0.55), bottom: rgb(0.86, 0.80, 0.55), breakable: true },
    BlockDef { name: "log",    top: rgb(0.72, 0.56, 0.36), side: rgb(0.42, 0.30, 0.18), bottom: rgb(0.72, 0.56, 0.36), breakable: true },
    BlockDef { name: "leaves", top: rgb(0.20, 0.48, 0.18), side: rgb(0.20, 0.48, 0.18), bottom: rgb(0.20, 0.48, 0.18), breakable: true },
    BlockDef { name: "planks", top: rgb(0.80, 0.63, 0.38), side: rgb(0.80, 0.63, 0.38), bottom: rgb(0.80, 0.63, 0.38), breakable: true },
    BlockDef { name: "snow",   top: rgb(0.93, 0.95, 0.98), side: rgb(0.93, 0.95, 0.98), bottom: rgb(0.93, 0.95, 0.98), breakable: true },
    BlockDef { name: "bedrock",top: rgb(0.16, 0.16, 0.18), side: rgb(0.16, 0.16, 0.18), bottom: rgb(0.16, 0.16, 0.18), breakable: false },
];

/// Цвет грани блока для вершин меша. `face_dir` — нормаль грани (±x,±y,±z).
pub fn face_color(id: u8, ny: f32) -> [f32; 3] {
    let def = &BLOCKS[id as usize];
    if ny > 0.5 {
        def.top
    } else if ny < -0.5 {
        def.bottom
    } else {
        def.side
    }
}

/// Блок для хотбара: клавиши 1..=9.
pub const HOTBAR: [u8; 9] = [
    ids::GRASS, ids::DIRT, ids::STONE, ids::SAND,
    ids::LOG, ids::LEAVES, ids::PLANKS, ids::SNOW, ids::BEDROCK,
];
