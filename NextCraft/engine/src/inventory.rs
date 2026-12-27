//! Player inventory — 36 слотов (9 hotbar + 27 main), стаки,
//! merge/split, carried stack, JSON persistence.
//!
//! Модель: клик LMB берёт/кладёт целый стак, RMB — половину.
//! `carried` — стак «на курсоре» между кликами.

use crate::items::{ItemId, ItemStack, block_of, item_of_block};

pub const HOTBAR_SIZE: usize = 9;
pub const MAIN_SIZE: usize = 27;
pub const SLOT_COUNT: usize = HOTBAR_SIZE + MAIN_SIZE; // 36

/// Инвентарь: [0..9) — hotbar, [9..36) — основной.
#[derive(Clone, Debug)]
pub struct Inventory {
    pub slots: [Option<ItemStack>; SLOT_COUNT],
    /// Выбранный слот hotbar (0..9).
    pub selected: usize,
    /// Стак на курсоре (между кликами в окне инвентаря).
    pub carried: Option<ItemStack>,
}

impl Default for Inventory {
    fn default() -> Self {
        Self {
            slots: [None; SLOT_COUNT],
            selected: 0,
            carried: None,
        }
    }
}

impl Inventory {
    /// Креативный стартовый набор: все placeable-блоки раздаются
    /// по стаком 64 (стекло — 16 по правилам стака).
    /// Прототип — режим «креатив», выживание появится позже.
    pub fn creative_fill(&mut self) {
        let mut slot = 0usize;
        for b in 1..crate::block::ids::COUNT as u8 {
            let def = &crate::block::BLOCKS[b as usize];
            if !def.placeable {
                continue;
            }
            let item = item_of_block(b);
            let count = def.stack_size;
            // По одному стаку на блок; остаток слотов — дубли основного.
            if slot < SLOT_COUNT {
                self.slots[slot] = Some(ItemStack::new(item, count));
                slot += 1;
            }
        }
        // Оставшиеся слоты: добиваем дублями камня для тестов установки.
        while slot < SLOT_COUNT {
            self.slots[slot] = Some(ItemStack::new(item_of_block(crate::block::ids::STONE), 64));
            slot += 1;
        }
    }

    /// Предмет в выбранном слоте hotbar.
    pub fn selected_stack(&self) -> Option<ItemStack> {
        self.slots[self.selected]
    }

    /// Block id выбранного предмета (для установки в мир).
    pub fn selected_block(&self) -> Option<u8> {
        self.selected_stack()
            .and_then(|s| block_of(s.item))
            .filter(|&b| crate::block::BLOCKS[b as usize].placeable)
    }

    /// Добавить стак в инвентарь (merge + пустые слоты).
    /// Возвращает остаток, который не влез.
    pub fn add(&mut self, stack: ItemStack) -> ItemStack {
        let mut remaining = stack;
        if remaining.is_empty() {
            return remaining;
        }
        // 1) Долить в существующие стаки того же предмета.
        for s in self.slots.iter_mut() {
            if remaining.count == 0 {
                break;
            }
            let Some(cur) = s else { continue };
            if cur.item == remaining.item {
                let space = cur.max_stack().saturating_sub(cur.count);
                let move_n = space.min(remaining.count);
                cur.count += move_n;
                remaining.count -= move_n;
            }
        }
        // 2) Пустые слоты.
        for s in self.slots.iter_mut() {
            if remaining.count == 0 {
                break;
            }
            if s.is_none() {
                let n = remaining.count.min(remaining.max_stack());
                *s = Some(ItemStack::new(remaining.item, n));
                remaining.count -= n;
            }
        }
        remaining
    }

    /// Убрать `n` штук выбранного предмета (установка блока).
    /// Возвращает true, если получилось.
    pub fn consume_selected(&mut self, n: u8) -> bool {
        let Some(stack) = self.slots[self.selected] else {
            return false;
        };
        if stack.count < n {
            return false;
        }
        if stack.count == n {
            self.slots[self.selected] = None;
        } else {
            self.slots[self.selected].as_mut().unwrap().count -= n;
        }
        true
    }

    /// Клик по слоту в окне инвентаря.
    /// `index` — 0..36 (9..35 main, 0..8 hotbar), `right` — ПКМ.
    /// Логика: пустая рука → взять стак/половину; с рукой → положить/
    /// объединить/обменять.
    pub fn click(&mut self, index: usize, right: bool) {
        if index >= SLOT_COUNT {
            return;
        }
        let slot = &mut self.slots[index];
        match (self.carried, *slot) {
            // Рука пуста.
            (None, None) => {}
            (None, Some(s)) => {
                let take = if right {
                    (s.count + 1) / 2
                } else {
                    s.count
                };
                self.carried = Some(ItemStack::new(s.item, take));
                if take == s.count {
                    *slot = None;
                } else {
                    slot.as_mut().unwrap().count -= take;
                }
            }
            // Рука с предметом.
            (Some(mut hand), target) => {
                match target {
                    // Пустой слот — кладём весь стак (или 1 при ПКМ).
                    None => {
                        let place = if right { 1 } else { hand.count };
                        *slot = Some(ItemStack::new(hand.item, place));
                        hand.count -= place;
                        self.carried = if hand.count > 0 { Some(hand) } else { None };
                    }
                    // Тот же предмет — объединяем.
                    Some(t) if t.item == hand.item => {
                        let space = t.max_stack().saturating_sub(t.count);
                        let move_n = if right {
                            space.min(hand.count).min(1)
                        } else {
                            space.min(hand.count)
                        };
                        if move_n > 0 {
                            slot.as_mut().unwrap().count += move_n;
                            hand.count -= move_n;
                            self.carried = if hand.count > 0 { Some(hand) } else { None };
                        } else {
                            // Стак полон — меняем местами.
                            *slot = Some(hand);
                            self.carried = Some(t);
                        }
                    }
                    // Другой предмет — обмен.
                    Some(t) => {
                        *slot = Some(hand);
                        self.carried = Some(t);
                    }
                }
            }
        }
    }

    /// Выбросить carried-стак (или None). Возвращает выкинутое.
    pub fn drop_carried(&mut self) -> Option<ItemStack> {
        self.carried.take()
    }

    /// Выбросить весь выбранный слот hotbar (Q).
    pub fn drop_selected(&mut self) -> Option<ItemStack> {
        self.slots[self.selected].take()
    }

    /// Переключить выбранный слот hotbar.
    pub fn select(&mut self, idx: usize) {
        if idx < HOTBAR_SIZE {
            self.selected = idx;
        }
    }

    /// Циклическое переключение hotbar (колесо мыши).
    pub fn cycle(&mut self, dir: i32) {
        let n = HOTBAR_SIZE as i32;
        self.selected = (self.selected as i32 + dir).rem_euclid(n) as usize;
    }

    /// JSON-сериализация для player state.
    pub fn to_json(&self) -> serde_json::Value {
        let slots: Vec<serde_json::Value> = self
            .slots
            .iter()
            .map(|s| match s {
                Some(st) => serde_json::json!({"item": st.item, "count": st.count}),
                None => serde_json::Value::Null,
            })
            .collect();
        serde_json::json!({
            "slots": slots,
            "selected": self.selected,
            "carried": self.carried.map(|c| serde_json::json!({"item": c.item, "count": c.count})),
        })
    }

    pub fn from_json(v: &serde_json::Value) -> Option<Self> {
        let mut inv = Inventory::default();
        let arr = v.get("slots")?.as_array()?;
        if arr.len() != SLOT_COUNT {
            return None;
        }
        for (i, cell) in arr.iter().enumerate() {
            if cell.is_null() {
                continue;
            }
            let item = cell.get("item")?.as_u64()? as ItemId;
            let count = cell.get("count")?.as_u64()? as u8;
            if item == 0 || count == 0 {
                continue;
            }
            inv.slots[i] = Some(ItemStack::new(item, count.min(99)));
        }
        inv.selected = v
            .get("selected")
            .and_then(|s| s.as_u64())
            .map(|s| (s as usize).min(HOTBAR_SIZE - 1))
            .unwrap_or(0);
        if let Some(c) = v.get("carried") {
            if let (Some(item), Some(count)) = (
                c.get("item").and_then(|i| i.as_u64()),
                c.get("count").and_then(|n| n.as_u64()),
            ) {
                inv.carried = Some(ItemStack::new(item as ItemId, count as u8));
            }
        }
        Some(inv)
    }
}

// ---------------------------------------------------------------------
// JSON-файл инвентаря рядом с player.json в корне мира
// ---------------------------------------------------------------------

pub fn inventory_path(root: &std::path::Path) -> std::path::PathBuf {
    root.join("inventory.json")
}

pub fn save_inventory(root: &std::path::Path, inv: &Inventory) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(&inv.to_json()).map_err(|e| e.to_string())?;
    std::fs::write(inventory_path(root), bytes).map_err(|e| format!("write inventory.json: {e}"))
}

pub fn load_inventory(root: &std::path::Path) -> Option<Inventory> {
    let text = std::fs::read_to_string(inventory_path(root)).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    Inventory::from_json(&v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stone() -> ItemStack {
        ItemStack::new(item_of_block(crate::block::ids::STONE), 64)
    }

    #[test]
    fn merge_and_split() {
        let mut inv = Inventory::default();
        inv.slots[0] = Some(ItemStack::new(item_of_block(crate::block::ids::STONE), 10));
        // Взять половину ПКМ.
        inv.click(0, true);
        assert_eq!(inv.carried.unwrap().count, 5);
        assert_eq!(inv.slots[0].unwrap().count, 5);
        // Положить обратно ЛКМ в пустой слот 20.
        inv.click(20, false);
        assert!(inv.carried.is_none());
        assert_eq!(inv.slots[20].unwrap().count, 5);
        // Объединение: клик по слоту 0 с рукой? рука пуста — берёт.
        inv.click(0, false);
        assert_eq!(inv.carried.unwrap().count, 5);
        // Клик по слоту 20 (тот же предмет) — merge до 10.
        inv.click(20, false);
        assert!(inv.carried.is_none());
        assert_eq!(inv.slots[20].unwrap().count, 10);
    }

    #[test]
    fn swap_different_items() {
        let mut inv = Inventory::default();
        inv.slots[0] = Some(stone());
        inv.slots[1] = Some(ItemStack::new(item_of_block(crate::block::ids::DIRT), 3));
        inv.click(0, false); // carried = stone 64
        inv.click(1, false); // обмен
        assert_eq!(inv.slots[1].unwrap().item, item_of_block(crate::block::ids::STONE));
        assert_eq!(inv.carried.unwrap().item, item_of_block(crate::block::ids::DIRT));
        assert_eq!(inv.carried.unwrap().count, 3);
    }

    #[test]
    fn add_overflow() {
        let mut inv = Inventory::default();
        for i in 0..SLOT_COUNT {
            inv.slots[i] = Some(stone());
        }
        let left = inv.add(stone());
        assert_eq!(left.count, 64); // всё занято полными стакмами
    }

    #[test]
    fn json_roundtrip() {
        let mut inv = Inventory::default();
        inv.creative_fill();
        inv.select(3);
        inv.slots[0] = Some(ItemStack::new(item_of_block(crate::block::ids::GLASS), 16));
        let json = inv.to_json();
        let back = Inventory::from_json(&json).unwrap();
        assert_eq!(back.selected, 3);
        assert_eq!(back.slots[0].unwrap().count, 16);
        assert_eq!(back.slots[9].unwrap().item, inv.slots[9].unwrap().item);
    }

    #[test]
    fn consume_selected() {
        let mut inv = Inventory::default();
        inv.slots[0] = Some(ItemStack::new(item_of_block(crate::block::ids::STONE), 3));
        inv.select(0);
        assert!(inv.consume_selected(2));
        assert_eq!(inv.slots[0].unwrap().count, 1);
        assert!(inv.consume_selected(1));
        assert!(inv.slots[0].is_none());
        assert!(!inv.consume_selected(1));
    }
}
