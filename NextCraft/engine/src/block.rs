//! Реестр блоков NextCraft. Цвета/текстуры — процедурные, без ассетов Minecraft.
//!
//! Каждый блок описывается [`BlockDef`]: имя, цвета граней, типичные
//! свойства (прочность, прозрачность, коллизии, стакаемость).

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
    pub const COBBLESTONE: u8 = 10;
    pub const GRAVEL: u8 = 11;
    pub const GLASS: u8 = 12;
    pub const WATER: u8 = 13;
    pub const COUNT: usize = 14;
}

pub const AIR: u8 = ids::AIR;

/// Тип блока — определяет категории для инвентаря/будущих механик.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BlockKind {
    Natural,   // генерируется миром
    Building,  // строительный материал
    Liquid,    // жидкости (базовая поддержка)
    Decorative,
}

/// Полное описание блока.
pub struct BlockDef {
    pub name: &'static str,
    /// Тип для categorization.
    pub kind: BlockKind,
    /// Цвета граней: (top, side, bottom) в sRGB 0..1.
    pub top: [f32; 3],
    pub side: [f32; 3],
    pub bottom: [f32; 3],
    /// Можно ли разрушить (bedrock — нет).
    pub breakable: bool,
    /// Можно ли установить из инвентаря.
    pub placeable: bool,
    /// Участвует ли в коллизиях игрока (вода — нет, стекло — да).
    pub collides: bool,
    /// Затеняет ли соседние грани (непрозрачный для mesh culling).
    /// Стекло/вода не occlude → видны грани соседних блоков.
    pub occludes: bool,
    /// При cull_same=true грани между двумя одинаковыми блоками прячутся
    /// (стекло↔стекло, вода↔вода).
    pub cull_same: bool,
    /// Твёрдость 0..1 — время разрушения (1 = мгновенно).
    /// Сейчас информационное поле; механика постепенного разрушения — E3.
    pub hardness: f32,
    /// Макс. стак в инвентаре.
    pub stack_size: u8,
}

const fn rgb(r: f32, g: f32, b: f32) -> [f32; 3] {
    [r, g, b]
}

macro_rules! def {
    ($name:literal, $kind:expr, $top:expr, $side:expr, $bottom:expr,
     $breakable:expr, $placeable:expr, $collides:expr, $occludes:expr,
     $cull_same:expr, $hardness:expr, $stack:expr) => {
        BlockDef {
            name: $name,
            kind: $kind,
            top: $top,
            side: $side,
            bottom: $bottom,
            breakable: $breakable,
            placeable: $placeable,
            collides: $collides,
            occludes: $occludes,
            cull_same: $cull_same,
            hardness: $hardness,
            stack_size: $stack,
        }
    };
}

pub const BLOCKS: [BlockDef; ids::COUNT] = [
    def!("air",        BlockKind::Natural,   rgb(0.0,0.0,0.0), rgb(0.0,0.0,0.0), rgb(0.0,0.0,0.0), false, false, false, false, false, 0.0, 0),
    def!("grass",      BlockKind::Natural,   rgb(0.42,0.72,0.29), rgb(0.55,0.42,0.28), rgb(0.55,0.42,0.28), true,  true,  true,  true,  false, 0.6, 64),
    def!("dirt",       BlockKind::Natural,   rgb(0.55,0.42,0.28), rgb(0.55,0.42,0.28), rgb(0.55,0.42,0.28), true,  true,  true,  true,  false, 0.5, 64),
    def!("stone",      BlockKind::Natural,   rgb(0.52,0.52,0.55), rgb(0.52,0.52,0.55), rgb(0.52,0.52,0.55), true,  true,  true,  true,  false, 1.5, 64),
    def!("sand",       BlockKind::Natural,   rgb(0.86,0.80,0.55), rgb(0.86,0.80,0.55), rgb(0.86,0.80,0.55), true,  true,  true,  true,  false, 0.5, 64),
    def!("log",        BlockKind::Natural,   rgb(0.72,0.56,0.36), rgb(0.42,0.30,0.18), rgb(0.72,0.56,0.36), true,  true,  true,  true,  false, 2.0, 64),
    def!("leaves",     BlockKind::Natural,   rgb(0.20,0.48,0.18), rgb(0.20,0.48,0.18), rgb(0.20,0.48,0.18), true,  true,  true,  true,  false, 0.2, 64),
    def!("planks",     BlockKind::Building,  rgb(0.80,0.63,0.38), rgb(0.80,0.63,0.38), rgb(0.80,0.63,0.38), true,  true,  true,  true,  false, 2.0, 64),
    def!("snow",       BlockKind::Natural,   rgb(0.93,0.95,0.98), rgb(0.93,0.95,0.98), rgb(0.93,0.95,0.98), true,  true,  true,  true,  false, 0.4, 64),
    def!("bedrock",    BlockKind::Natural,   rgb(0.16,0.16,0.18), rgb(0.16,0.16,0.18), rgb(0.16,0.16,0.18), false, false, true,  true,  false, 0.0, 64),
    def!("cobblestone",BlockKind::Building,  rgb(0.46,0.46,0.48), rgb(0.46,0.46,0.48), rgb(0.46,0.46,0.48), true,  true,  true,  true,  false, 2.0, 64),
    def!("gravel",     BlockKind::Natural,   rgb(0.52,0.48,0.44), rgb(0.52,0.48,0.44), rgb(0.52,0.48,0.44), true,  true,  true,  true,  false, 0.6, 64),
    def!("glass",      BlockKind::Decorative,rgb(0.75,0.88,0.92), rgb(0.75,0.88,0.92), rgb(0.75,0.88,0.92), true,  true,  true,  false, true,  0.3, 16),
    def!("water",      BlockKind::Liquid,    rgb(0.20,0.45,0.85), rgb(0.20,0.45,0.85), rgb(0.20,0.45,0.85), false, true,  false, false, true,  0.0, 64),
];

/// Участвует ли блок в коллизиях игрока.
#[inline]
pub fn collides(id: u8) -> bool {
    id != AIR && BLOCKS[id as usize].collides
}

/// Затеняет ли блок соседние грани (непрозрачный).
#[inline]
pub fn occludes(id: u8) -> bool {
    id != AIR && BLOCKS[id as usize].occludes
}

/// Должна ли грань `id` блока к скрытию из-за соседа `nid`.
/// Прячет: сплошной сосед, либо тот же «прозрачный» тип (стекло/вода).
#[inline]
pub fn face_hidden(id: u8, nid: u8) -> bool {
    if nid == AIR {
        return false;
    }
    if occludes(nid) {
        return true;
    }
    nid == id && BLOCKS[id as usize].cull_same
}

/// Backwards-compatible alias: «твёрдый» = collides (физика + raycast).
#[inline]
pub fn is_solid(id: u8) -> bool {
    collides(id)
}

/// Цвет грани блока для вершин меша. `face_dir` — нормаль грани (±x,±y,±z).
#[allow(dead_code)]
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

/// Креативный набор теперь формируется в `inventory::Inventory::creative_fill`
/// из всех `placeable`-блоков — фиксированный HOTBAR не нужен.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_integrity() {
        assert_eq!(BLOCKS.len(), ids::COUNT);
        assert_eq!(BLOCKS[ids::AIR as usize].name, "air");
        for (i, b) in BLOCKS.iter().enumerate() {
            assert!(!b.name.is_empty(), "block {i} has empty name");
            assert!(b.stack_size <= 64);
        }
    }

    #[test]
    fn collision_and_occlusion_flags() {
        assert!(collides(ids::STONE));
        assert!(collides(ids::GLASS));       // стекло твёрдое для игрока
        assert!(!collides(ids::WATER));      // вода проходима
        assert!(occludes(ids::STONE));
        assert!(!occludes(ids::GLASS));
        assert!(!occludes(ids::WATER));
        // Грань стекло-стекло скрывается, стекло-камень — тоже
        // (непрозрачный сосед прячет любую соседнюю грань).
        assert!(face_hidden(ids::GLASS, ids::GLASS));
        assert!(face_hidden(ids::GLASS, ids::STONE));
        assert!(!face_hidden(ids::STONE, ids::GLASS));
        assert!(face_hidden(ids::STONE, ids::STONE));
    }
}
