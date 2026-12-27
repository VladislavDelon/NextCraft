//! Item system — реестр предметов NextCraft.
//!
//! Предмет — это то, что лежит в инвентаре и что можно ставить/ломать.
//! Сейчас все предметы — блочные (1:1 с block id), но реестр
//! спроектирован под будущие инструменты/еду/ресурсы: id >= 256
//! зарезервирован под не-блочные предметы.

use crate::block;

/// ItemId — u16: 1..=255 блочные предметы (id == block id),
/// 256+ — не-блочные (инструменты, еда и т.д., E3+).
pub type ItemId = u16;

/// Первая свободная зона для не-блочных предметов.
pub const NON_BLOCK_BASE: ItemId = 256;

/// Категория предмета для UI/будущего крафта.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ItemKind {
    /// Блочный предмет — ставится в мир как блок.
    Block(u8),
    /// Инструмент (будущее).
    Tool,
    /// Еда (будущее).
    Food,
    /// Расходник/ресурс (будущее).
    Material,
}

/// Описание предмета.
pub struct ItemDef {
    pub name: &'static str,
    pub kind: ItemKind,
    /// Макс. количество в одном стаке.
    pub stack_size: u8,
}

/// Блочный предмет → item id (совпадает с block id).
#[inline]
pub fn item_of_block(block_id: u8) -> ItemId {
    block_id as ItemId
}

/// Item id → block id, если предмет блочный.
#[inline]
pub fn block_of(item: ItemId) -> Option<u8> {
    if item == 0 || item >= NON_BLOCK_BASE {
        return None;
    }
    let b = item as u8;
    if b < block::ids::COUNT as u8 {
        Some(b)
    } else {
        None
    }
}

/// Описание предмета по id. Блочные id делегируются в block::BLOCKS.
pub fn item_def(item: ItemId) -> Option<ItemDef> {
    if let Some(b) = block_of(item) {
        let def = &block::BLOCKS[b as usize];
        return Some(ItemDef {
            name: def.name,
            kind: ItemKind::Block(b),
            stack_size: def.stack_size,
        });
    }
    // Не-блочные предметы — пока нет; реестр расширится в E3.
    None
}

/// Стак предметов в инвентаре.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ItemStack {
    pub item: ItemId,
    pub count: u8,
}

impl ItemStack {
    pub fn new(item: ItemId, count: u8) -> Self {
        Self { item, count }
    }

    pub fn is_empty(&self) -> bool {
        self.item == 0 || self.count == 0
    }

    /// Макс. размер стака для этого предмета.
    pub fn max_stack(&self) -> u8 {
        item_def(self.item).map(|d| d.stack_size).unwrap_or(64)
    }

    /// Сколько ещё влезет в стак.
    pub fn free_space(&self) -> u8 {
        self.max_stack().saturating_sub(self.count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_item_mapping() {
        assert_eq!(item_of_block(block::ids::STONE), 3);
        assert_eq!(block_of(3), Some(block::ids::STONE));
        assert_eq!(block_of(0), None);
        assert_eq!(block_of(300), None);
        assert_eq!(block_of(99), None); // вне COUNT
    }

    #[test]
    fn stack_limits() {
        let mut s = ItemStack::new(item_of_block(block::ids::GLASS), 10);
        assert_eq!(s.max_stack(), 16); // стекло стакается по 16
        s.count = 20;
        assert_eq!(s.free_space(), 0);
        let stone = ItemStack::new(item_of_block(block::ids::STONE), 60);
        assert_eq!(stone.free_space(), 4);
    }
}
