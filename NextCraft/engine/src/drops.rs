//! Dropped item entities — предметы, выброшенные игроком (Q) или
//! оставшиеся после разрушения блока при полном инвентаре.
//!
//! Физика простая: гравитация + земля, подбор в радиусе ~1.6 блока.
//! Рендер — камера-facing квад с текстурой блока из атласа.

use glam::DVec3;

use crate::items::ItemStack;
use crate::world::World;

const GRAVITY: f64 = 18.0;
const PICKUP_DIST: f64 = 1.7;
const HALF_SIZE: f64 = 0.18;
const MAX_AGE: f64 = 300.0; // 5 минут — потом исчезают

#[derive(Clone, Debug)]
pub struct DroppedItem {
    pub pos: DVec3,          // центр квада
    pub vel: DVec3,
    pub stack: ItemStack,
    pub age: f64,
}

impl DroppedItem {
    pub fn new(pos: DVec3, stack: ItemStack) -> Self {
        Self {
            pos,
            vel: DVec3::new(0.0, 2.0, 0.0),
            stack,
            age: 0.0,
        }
    }
}

/// Список дропов мира (не персистентится — упрощение прототипа).
#[derive(Default)]
pub struct Drops {
    pub items: Vec<DroppedItem>,
}

impl Drops {
    pub fn spawn(&mut self, pos: DVec3, stack: ItemStack) {
        if !stack.is_empty() {
            self.items.push(DroppedItem::new(pos, stack));
        }
    }

    /// Шаг физики + подбор. Возвращает стаки, подобранные игроком
    /// (для добавления в инвентарь снаружи).
    pub fn update(&mut self, world: &World, player_pos: DVec3, player_eye: DVec3, dt: f64) -> Vec<ItemStack> {
        let mut picked = Vec::new();
        self.items.retain_mut(|d| {
            d.age += dt;
            if d.age > MAX_AGE {
                return false;
            }
            // Гравитация.
            d.vel.y -= GRAVITY * dt;
            if d.vel.y < -20.0 {
                d.vel.y = -20.0;
            }
            // Интеграция с осью Y: приземление на твёрдый блок.
            let next_y = d.pos.y + d.vel.y * dt;
            let feet = next_y - HALF_SIZE;
            let bx = d.pos.x.floor() as i32;
            let by = feet.floor() as i32;
            let bz = d.pos.z.floor() as i32;
            if world.is_solid_at(bx, by, bz) && d.vel.y < 0.0 {
                d.pos.y = by as f64 + 1.0 + HALF_SIZE + 0.01;
                d.vel.y = 0.0;
                d.vel.x *= 0.6;
                d.vel.z *= 0.6;
            } else {
                d.pos.y = next_y;
            }
            // Горизонтальный дрейф затухает.
            d.pos.x += d.vel.x * dt;
            d.pos.z += d.vel.z * dt;
            d.vel.x *= 1.0 - 2.0 * dt;
            d.vel.z *= 1.0 - 2.0 * dt;
            // Подбор: ближайший к глазам игрока дроп в радиусе.
            let dist = d.pos.distance(player_eye);
            if dist < PICKUP_DIST {
                picked.push(d.stack);
                return false;
            }
            // Не даём дропам уйти под мир.
            d.pos.y = d.pos.y.max(1.0);
            true
        });
        let _ = player_pos;
        picked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::item_of_block;

    #[test]
    fn spawn_and_pickup() {
        // Мир без блоков — генерация не нужна, World::open требует dir.
        let dir = std::env::temp_dir().join(format!("nce-drops-{}", std::process::id()));
        let mut world = crate::world::World::open(&dir, "t".into()).unwrap();
        world.insert_generated(crate::world::ChunkPos { x: 0, z: 0 });
        let mut drops = Drops::default();
        drops.spawn(DVec3::new(8.5, 40.0, 8.5), ItemStack::new(item_of_block(3), 5));
        assert_eq!(drops.items.len(), 1);
        // Подбираем «рядом» с игроком.
        let picked = drops.update(&world, DVec3::new(8.5, 40.0, 8.5), DVec3::new(8.5, 41.6, 8.5), 0.016);
        assert_eq!(picked.len(), 1);
        assert_eq!(picked[0].count, 5);
        assert!(drops.items.is_empty());
        world.save_all();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
