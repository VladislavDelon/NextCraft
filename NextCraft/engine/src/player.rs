//! Игрок: FPS-камера, WASD, мышь, прыжок, гравитация, AABB-коллизии
//! с вокселями,raycast для разрушения/установки блоков.

use glam::DVec3;

use crate::world::{World, WORLD_HEIGHT};

pub const EYE_HEIGHT: f64 = 1.62;
pub const HALF_WIDTH: f64 = 0.3;
pub const HEIGHT: f64 = 1.8;
const GRAVITY: f64 = 28.0;
const JUMP_VEL: f64 = 9.2;
const WALK_SPEED: f64 = 4.4;
const SPRINT_MULT: f64 = 1.45;
const FLY_SPEED: f64 = 12.0;

pub struct Player {
    /// Позиция ног (центр AABB по XZ).
    pub pos: DVec3,
    pub vel: DVec3,
    pub yaw: f64,   // радианы, 0 = -Z? (см. forward())
    pub pitch: f64,
    pub on_ground: bool,
    pub fly: bool,
    pub spawn_set: bool,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            pos: DVec3::ZERO,
            vel: DVec3::ZERO,
            yaw: 0.0,
            pitch: -0.15,
            on_ground: false,
            fly: false,
            spawn_set: false,
        }
    }
}

impl Player {
    pub fn eye_pos(&self) -> DVec3 {
        self.pos + DVec3::new(0.0, EYE_HEIGHT, 0.0)
    }

    /// Направление взгляда (нормализованное).
    pub fn look_dir(&self) -> DVec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        // yaw=0 → смотрим на -Z (как в Minecraft).
        DVec3::new(-sy * cp, sp, -cy * cp)
    }

    pub fn forward_xz(&self) -> DVec3 {
        let (sy, cy) = self.yaw.sin_cos();
        DVec3::new(-sy, 0.0, -cy).normalize()
    }

    pub fn right_xz(&self) -> DVec3 {
        let f = self.forward_xz();
        DVec3::new(-f.z, 0.0, f.x)
    }

    /// Спавн: поверхность под (8,8) чанка (0,0).
    pub fn spawn(world: &World) -> Self {
        let mut p = Player::default();
        let h = surface_at(world, 8, 8);
        p.pos = DVec3::new(8.5, h as f64 + 1.0, 8.5);
        p.spawn_set = true;
        p
    }

    /// Один шаг физики. `input` — WASD + jump, уже нормализовано по осям.
    pub fn update(&mut self, world: &World, dt: f64, move_x: f64, move_z: f64, jump: bool, sprint: bool) {
        let dt = dt.clamp(0.0, 0.1);
        let speed = if self.fly {
            FLY_SPEED
        } else {
            WALK_SPEED * if sprint { SPRINT_MULT } else { 1.0 }
        };

        // Желаемая скорость в мире.
        let wish = self.forward_xz() * move_z + self.right_xz() * move_x;
        let wish = if wish.length_squared() > 1.0 { wish.normalize() } else { wish };
        let target_vx = wish.x * speed;
        let target_vz = wish.z * speed;

        if self.fly {
            // Полёт: вертикаль по Y (Space вверх, Shift вниз — через jump flag
            // и отдельный descend; здесь jump = вверх, а вниз — если движок
            // передаёт отрицательную вертикаль в move_y? Упростим: полёт
            // вертикальный в app через vel.y напрямую).
            let accel = 12.0;
            self.vel.x += (target_vx - self.vel.x) * (accel * dt).min(1.0);
            self.vel.z += (target_vz - self.vel.z) * (accel * dt).min(1.0);
        } else {
            let accel = if self.on_ground { 14.0 } else { 3.5 };
            self.vel.x += (target_vx - self.vel.x) * (accel * dt).min(1.0);
            self.vel.z += (target_vz - self.vel.z) * (accel * dt).min(1.0);
            self.vel.y -= GRAVITY * dt;
            // Терминальная скорость — иначе на больших dt туннелируем
            // сквозь тонкий пол.
            if self.vel.y < -45.0 {
                self.vel.y = -45.0;
            }
            if jump && self.on_ground {
                self.vel.y = JUMP_VEL;
                self.on_ground = false;
            }
        }

        // Интеграция по осям с коллизиями.
        self.move_axis(world, 0, self.vel.x * dt);
        self.move_axis(world, 2, self.vel.z * dt);
        self.move_axis(world, 1, self.vel.y * dt);

        // Торможение на земле при отсутствии ввода.
        if self.on_ground && move_x == 0.0 && move_z == 0.0 && !self.fly {
            let f = (10.0 * dt).min(1.0);
            self.vel.x *= 1.0 - f;
            self.vel.z *= 1.0 - f;
        }
    }

    fn move_axis(&mut self, world: &World, axis: usize, delta: f64) {
        if delta == 0.0 {
            if axis == 1 {
                self.on_ground = false;
            }
            return;
        }
        let mut pos = self.pos;
        match axis {
            0 => pos.x += delta,
            1 => pos.y += delta,
            _ => pos.z += delta,
        }
        if !self.collides(world, pos) {
            self.pos = pos;
            if axis == 1 && delta < 0.0 {
                self.on_ground = true;
            }
            return;
        }
        // Коллизия — двигаемся до границы блока.
        if axis == 1 {
            if delta < 0.0 {
                // Приземлились: y = верхняя грань блока под ногами.
                let feet_y = pos.y.floor() as i32;
                self.pos.y = feet_y as f64 + 1.0 - 0.001;
                self.vel.y = 0.0;
                self.on_ground = true;
            } else {
                // Уперлись головой.
                let head_y = (pos.y + HEIGHT).floor() as i32;
                self.pos.y = head_y as f64 - HEIGHT - 0.001;
                self.vel.y = 0.0;
            }
        } else {
            // Горизонтальная коллизия: гасим только скорость этой оси.
            match axis {
                0 => self.vel.x = 0.0,
                2 => self.vel.z = 0.0,
                _ => {}
            }
        }
    }

    /// Пересекает ли AABB игрока хоть один твёрдый блок.
    fn collides(&self, world: &World, pos: DVec3) -> bool {
        let min_x = (pos.x - HALF_WIDTH).floor() as i32;
        let max_x = (pos.x + HALF_WIDTH).ceil() as i32;
        let min_y = pos.y.floor() as i32;
        let max_y = (pos.y + HEIGHT).ceil() as i32;
        let min_z = (pos.z - HALF_WIDTH).floor() as i32;
        let max_z = (pos.z + HALF_WIDTH).ceil() as i32;
        for y in min_y..=max_y {
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    if world.is_solid_at(x, y, z) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Raycast (Amanatides–Woo) до MAX_DIST блоков. Возвращает
    /// (блок, предыдущая пустая клетка для установки).
    pub fn raycast(&self, world: &World, max_dist: f64) -> Option<((i32, i32, i32), (i32, i32, i32))> {
        let origin = self.eye_pos();
        let dir = self.look_dir();
        let mut x = origin.x.floor() as i32;
        let mut y = origin.y.floor() as i32;
        let mut z = origin.z.floor() as i32;
        let step_x = if dir.x > 0.0 { 1 } else { -1 };
        let step_y = if dir.y > 0.0 { 1 } else { -1 };
        let step_z = if dir.z > 0.0 { 1 } else { -1 };
        let t_delta_x = if dir.x != 0.0 { (1.0 / dir.x).abs() } else { f64::INFINITY };
        let t_delta_y = if dir.y != 0.0 { (1.0 / dir.y).abs() } else { f64::INFINITY };
        let t_delta_z = if dir.z != 0.0 { (1.0 / dir.z).abs() } else { f64::INFINITY };
        let mut t_max_x = if dir.x != 0.0 {
            let next = if step_x > 0 { x as f64 + 1.0 } else { x as f64 };
            (next - origin.x) / dir.x
        } else { f64::INFINITY };
        let mut t_max_y = if dir.y != 0.0 {
            let next = if step_y > 0 { y as f64 + 1.0 } else { y as f64 };
            (next - origin.y) / dir.y
        } else { f64::INFINITY };
        let mut t_max_z = if dir.z != 0.0 {
            let next = if step_z > 0 { z as f64 + 1.0 } else { z as f64 };
            (next - origin.z) / dir.z
        } else { f64::INFINITY };
        let mut t = 0.0;
        let mut px = x;
        let mut py = y;
        let mut pz = z;
        loop {
            if world.is_solid_at(x, y, z) && t > 0.0 {
                return Some(((x, y, z), (px, py, pz)));
            }
            // Запоминаем текущую (пустую) клетку — она «предыдущая» для
            // следующего solid-блока, в неё можно ставить блок.
            px = x;
            py = y;
            pz = z;
            if t_max_x < t_max_y && t_max_x < t_max_z {
                if t_max_x > max_dist { return None; }
                x += step_x;
                t = t_max_x;
                t_max_x += t_delta_x;
            } else if t_max_y < t_max_z {
                if t_max_y > max_dist { return None; }
                y += step_y;
                t = t_max_y;
                t_max_y += t_delta_y;
            } else {
                if t_max_z > max_dist { return None; }
                z += step_z;
                t = t_max_z;
                t_max_z += t_delta_z;
            }
            if y < 0 || y >= WORLD_HEIGHT as i32 {
                return None;
            }
        }
    }
}

fn surface_at(world: &World, wx: i32, wz: i32) -> i32 {
    for y in (0..WORLD_HEIGHT as i32).rev() {
        if world.is_solid_at(wx, y, wz) {
            return y;
        }
    }
    30
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_dir_cardinal() {
        let mut p = Player::default();
        p.pitch = 0.0;
        p.yaw = 0.0;
        let d = p.look_dir();
        assert!((d.z + 1.0).abs() < 1e-6);
        p.yaw = std::f64::consts::FRAC_PI_2;
        let d = p.look_dir();
        assert!(d.x < -0.9, "yaw=pi/2 should look -X, got {d:?}");
    }
}
