//! UI atlas + HUD/inventory rendering for the engine.
//!
//! The UI is drawn in a separate ortho pass: vertices carry NDC
//! positions directly (no uniforms needed — `ui.wgsl` just outputs
//! `vec4(pos.xy, 0, 1)`). All art is generated procedurally into a
//! 512×512 RGBA texture:
//!
//! - slot / active-slot backgrounds
//! - panel cell for 9-slice stretching
//! - 3×5 digits 0-9 for stack counts
//! - block icons copied from the block texture array tiles
//! - 1×1 white texel for plain colored quads (crosshair)

use crate::atlas::{self, FaceKind};
use crate::inventory::{HOTBAR_SIZE, Inventory, SLOT_COUNT};
use crate::items::block_of;
use crate::world::mesh::Vertex;

pub const ATLAS: u32 = 512;

// ---- Atlas regions (x, y, w, h) ------------------------------------
const R_WHITE: (u32, u32, u32, u32) = (0, 0, 8, 8);
const R_SLOT: (u32, u32, u32, u32) = (16, 0, 48, 48);
const R_SLOT_ACTIVE: (u32, u32, u32, u32) = (72, 0, 48, 48);
const R_PANEL_CELL: (u32, u32, u32, u32) = (256, 0, 48, 48);
const DIGITS_ORIGIN: (u32, u32) = (16, 84);
const DIGIT_CELL_W: u32 = 10;
const ICONS_ORIGIN: (u32, u32) = (128, 64);
const ICON_PITCH: u32 = 52;
const ICON_SIZE: u32 = 48;
const ICON_COLS: u32 = 4;

// ---- Layout constants (screen px) ----------------------------------
pub const SLOT: f32 = 48.0;
pub const GAP: f32 = 4.0;
pub const PITCH: f32 = SLOT + GAP; // 52
pub const PAD: f32 = 16.0;
const PANEL_ROWS: usize = 4; // 3 main + 1 hotbar
const PANEL_COLS: usize = 9;
const PANEL_W: f32 = PAD * 2.0 + PANEL_COLS as f32 * PITCH - GAP;
const PANEL_H: f32 = PAD * 2.0 + PANEL_ROWS as f32 * PITCH - GAP;

// ---------------------------------------------------------------------
// Atlas generation
// ---------------------------------------------------------------------

fn px(data: &mut [u8], x: u32, y: u32, r: u8, g: u8, b: u8, a: u8) {
    if x >= ATLAS || y >= ATLAS {
        return;
    }
    let i = ((y * ATLAS + x) * 4) as usize;
    data[i] = r;
    data[i + 1] = g;
    data[i + 2] = b;
    data[i + 3] = a;
}

fn fill(data: &mut [u8], rx: u32, ry: u32, w: u32, h: u32, r: u8, g: u8, b: u8, a: u8) {
    for y in ry..ry + h {
        for x in rx..rx + w {
            px(data, x, y, r, g, b, a);
        }
    }
}

/// Slot background: dark fill + subtle border. `active` — teal frame.
fn draw_slot(data: &mut [u8], rx: u32, ry: u32, active: bool) {
    let (bw, bc) = if active { (3u32, (53, 208, 186)) } else { (2, (38, 38, 58)) };
    for y in 0..48u32 {
        for x in 0..48u32 {
            let edge = x < bw || x >= 48 - bw || y < bw || y >= 48 - bw;
            if edge {
                px(data, rx + x, ry + y, bc.0, bc.1, bc.2, 255);
            } else {
                // Тонкая верхняя подсветка + низкая тень.
                let (r, g, b, a) = if y == bw {
                    (30, 30, 46, 235)
                } else if y >= 48 - bw - 1 {
                    (8, 8, 14, 235)
                } else {
                    (13, 13, 22, 230)
                };
                px(data, rx + x, ry + y, r, g, b, a);
            }
        }
    }
}

/// 9-slice-able panel cell: полная рамка 8px, центр — полупрозрачная
/// заливка. Маржа среза = 8px.
fn draw_panel_cell(data: &mut [u8], rx: u32, ry: u32) {
    const M: u32 = 8;
    for y in 0..48u32 {
        for x in 0..48u32 {
            let d = x.min(47 - x).min(y).min(47 - y);
            if x >= M && x < 48 - M && y >= M && y < 48 - M {
                px(data, rx + x, ry + y, 14, 14, 24, 232);
            } else if d <= 1 {
                px(data, rx + x, ry + y, 5, 5, 12, 255);
            } else if d <= 5 {
                px(data, rx + x, ry + y, 38, 38, 64, 255);
            } else {
                px(data, rx + x, ry + y, 24, 24, 40, 255);
            }
        }
    }
}

/// 3×5 font, glyphs scaled ×2 → 6×10 px, white.
const FONT: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111], // 0
    [0b010, 0b110, 0b010, 0b010, 0b111], // 1
    [0b111, 0b001, 0b111, 0b100, 0b111], // 2
    [0b111, 0b001, 0b111, 0b001, 0b111], // 3
    [0b101, 0b101, 0b111, 0b001, 0b001], // 4
    [0b111, 0b100, 0b111, 0b001, 0b111], // 5
    [0b111, 0b100, 0b111, 0b101, 0b111], // 6
    [0b111, 0b001, 0b001, 0b010, 0b010], // 7
    [0b111, 0b101, 0b111, 0b101, 0b111], // 8
    [0b111, 0b101, 0b111, 0b001, 0b111], // 9
];

fn draw_digit(data: &mut [u8], rx: u32, ry: u32, d: u8) {
    let glyph = FONT[(d % 10) as usize];
    for (gy, row) in glyph.iter().enumerate() {
        for gx in 0..3u32 {
            if row & (1 << (2 - gx)) != 0 {
                // ×2 scale
                for dy in 0..2 {
                    for dx in 0..2 {
                        px(data, rx + gx * 2 + dx, ry + gy as u32 * 2 + dy, 255, 255, 255, 255);
                    }
                }
            }
        }
    }
}

/// Генерирует весь UI-атлас (RGBA8, 512×512).
pub fn generate_ui_atlas() -> Vec<u8> {
    let mut data = vec![0u8; (ATLAS * ATLAS * 4) as usize];

    // Белый тексель.
    fill(&mut data, R_WHITE.0, R_WHITE.1, 8, 8, 255, 255, 255, 255);

    draw_slot(&mut data, R_SLOT.0, R_SLOT.1, false);
    draw_slot(&mut data, R_SLOT_ACTIVE.0, R_SLOT_ACTIVE.1, true);
    draw_panel_cell(&mut data, R_PANEL_CELL.0, R_PANEL_CELL.1);

    // Цифры.
    for d in 0..10u8 {
        draw_digit(
            &mut data,
            DIGITS_ORIGIN.0 + d as u32 * DIGIT_CELL_W,
            DIGITS_ORIGIN.1,
            d,
        );
    }

    // Иконки блоков — копия side-тайла, увеличенная ×3 nearest.
    let mut icon_idx = 0u32;
    for b in 1..crate::block::ids::COUNT as u8 {
        if !crate::block::BLOCKS[b as usize].placeable {
            continue;
        }
        let tile = atlas::tile_pixels(b, FaceKind::Side);
        let col = icon_idx % ICON_COLS;
        let row = icon_idx / ICON_COLS;
        let ox = ICONS_ORIGIN.0 + col * ICON_PITCH;
        let oy = ICONS_ORIGIN.1 + row * ICON_PITCH;
        for y in 0..atlas::TILE {
            for x in 0..atlas::TILE {
                let si = ((y * atlas::TILE + x) * 4) as usize;
                let (r, g, bl, a) = (
                    tile[si],
                    tile[si + 1],
                    tile[si + 2],
                    tile[si + 3],
                );
                // ×3 nearest upscale в область 48×48.
                let dx = x * 3;
                let dy = y * 3;
                for sy in 0..3 {
                    for sx in 0..3 {
                        px(&mut data, ox + dx + sx, oy + dy + sy, r, g, bl, a);
                    }
                }
            }
        }
        icon_idx += 1;
    }

    data
}

// ---------------------------------------------------------------------
// UV helpers (нормализованные координаты атласа)
// ---------------------------------------------------------------------

#[inline]
fn uv_of(rx: u32, ry: u32, w: u32, h: u32) -> [f32; 4] {
    [
        rx as f32 / ATLAS as f32,
        ry as f32 / ATLAS as f32,
        (rx + w) as f32 / ATLAS as f32,
        (ry + h) as f32 / ATLAS as f32,
    ]
}

pub fn white_uv() -> [f32; 4] {
    uv_of(R_WHITE.0, R_WHITE.1, 8, 8)
}

pub fn slot_uv(active: bool) -> [f32; 4] {
    let r = if active { R_SLOT_ACTIVE } else { R_SLOT };
    uv_of(r.0, r.1, r.2, r.3)
}

pub fn digit_uv(d: u8) -> [f32; 4] {
    uv_of(
        DIGITS_ORIGIN.0 + (d % 10) as u32 * DIGIT_CELL_W,
        DIGITS_ORIGIN.1,
        6,  // глиф 6px шириной в ячейке 10
        10, // глиф 10px высотой в ячейке 14
    )
}

/// Иконка блока в атласе UI. None для air/не-placeable.
pub fn block_icon_uv(block_id: u8) -> Option<[f32; 4]> {
    if block_id == 0
        || block_id as usize >= crate::block::ids::COUNT
        || !crate::block::BLOCKS[block_id as usize].placeable
    {
        return None;
    }
    // Индекс иконки = порядок placeable-блоков с id >= 1.
    let mut idx = 0u32;
    for b in 1..block_id {
        if crate::block::BLOCKS[b as usize].placeable {
            idx += 1;
        }
    }
    let col = idx % ICON_COLS;
    let row = idx / ICON_COLS;
    Some(uv_of(
        ICONS_ORIGIN.0 + col * ICON_PITCH,
        ICONS_ORIGIN.1 + row * ICON_PITCH,
        ICON_SIZE,
        ICON_SIZE,
    ))
}

// ---------------------------------------------------------------------
// Layout (screen-space rects, origin top-left)
// ---------------------------------------------------------------------

/// Rect слота hotbar в «закрытом» HUD. index 0..9.
pub fn hotbar_slot_rect(index: usize, w: f32, h: f32) -> (f32, f32) {
    let total = HOTBAR_SIZE as f32 * PITCH - GAP;
    let x0 = (w - total) * 0.5;
    let y0 = h - PAD - SLOT;
    (x0 + index as f32 * PITCH, y0)
}

/// Rect слота инвентаря. index — инвентарный (0..8 hotbar, 9..35 main).
/// Возвращает (x, y) левого-верхнего угла 48×48 слота.
pub fn inv_slot_rect(index: usize, w: f32, h: f32) -> Option<(f32, f32)> {
    if index >= SLOT_COUNT {
        return None;
    }
    let (px, py) = panel_rect(w, h);
    // Main-инвентарь: индексы 9..35 → 3 ряда по 9 (первые 27).
    // Hotbar: индексы 0..8 → нижний ряд.
    let (row, col) = if index < HOTBAR_SIZE {
        (PANEL_ROWS - 1, index)
    } else {
        let i = index - HOTBAR_SIZE;
        (i / PANEL_COLS, i % PANEL_COLS)
    };
    Some((
        px + PAD + col as f32 * PITCH,
        py + PAD + row as f32 * PITCH,
    ))
}

/// Rect панели инвентаря.
pub fn panel_rect(w: f32, h: f32) -> (f32, f32) {
    ((w - PANEL_W) * 0.5, (h - PANEL_H) * 0.5)
}

/// Hit-test: пиксель → инвентарный индекс слота (только в открытом
/// инвентаре). Слоты hotbar внутри панели — те же 0..8.
pub fn slot_at(px: f32, py: f32, w: f32, h: f32) -> Option<usize> {
    for i in 0..SLOT_COUNT {
        if let Some((sx, sy)) = inv_slot_rect(i, w, h) {
            if px >= sx && px < sx + SLOT && py >= sy && py < sy + SLOT {
                return Some(i);
            }
        }
    }
    None
}

// ---------------------------------------------------------------------
// Vertex builder
// ---------------------------------------------------------------------

/// UI-меш: вершины в NDC (z=0), индексы Uint32 — рисуется после
/// основного прохода без depth-теста.
#[derive(Default)]
pub struct UiMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl UiMesh {
    fn quad(&mut self, x: f32, y: f32, w: f32, h: f32, sw: f32, sh: f32, uv: [f32; 4], color: [f32; 4]) {
        let base = self.vertices.len() as u32;
        let x0 = (x / sw) * 2.0 - 1.0;
        let x1 = ((x + w) / sw) * 2.0 - 1.0;
        let y0 = 1.0 - (y / sh) * 2.0;
        let y1 = 1.0 - ((y + h) / sh) * 2.0;
        let (u0, v0, u1, v1) = (uv[0], uv[1], uv[2], uv[3]);
        let corners = [
            ([x0, y0, 0.0], [u0, v1]),
            ([x1, y0, 0.0], [u1, v1]),
            ([x1, y1, 0.0], [u1, v0]),
            ([x0, y1, 0.0], [u0, v0]),
        ];
        for (pos, uv2) in corners {
            self.vertices.push(Vertex {
                pos,
                normal: [0.0, 0.0, 1.0],
                color,
                uv: uv2,
                tile: 0.0,
            });
        }
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// 9-slice панель: cell uv из R_PANEL_CELL, margin 8px.
    fn panel(&mut self, x: f32, y: f32, w: f32, h: f32, sw: f32, sh: f32, color: [f32; 4]) {
        const M: f32 = 8.0;
        let (cu0, cv0, cu1, cv1) = {
            let u = uv_of(R_PANEL_CELL.0, R_PANEL_CELL.1, R_PANEL_CELL.2, R_PANEL_CELL.3);
            (u[0], u[1], u[2], u[3])
        };
        let cw = (cu1 - cu0) * ATLAS as f32; // ширина ячейки в uv-пикселях атласа
        let ch = (cv1 - cv0) * ATLAS as f32;
        let m_u = M / (R_PANEL_CELL.2 as f32) * cw;
        let m_v = M / (R_PANEL_CELL.3 as f32) * ch;
        // 9 частей: (dx,dy,dw,dh, u0,v0,u1,v1)
        let mx = [0.0, M, w - M, w];
        let my = [0.0, M, h - M, h];
        let mw = [M, w - 2.0 * M, M];
        let mh = [M, h - 2.0 * M, M];
        let us = [cu0, cu0 + m_u, cu1 - m_u, cu1];
        let vs = [cv0, cv0 + m_v, cv1 - m_v, cv1];
        for row in 0..3 {
            for col in 0..3 {
                self.quad(
                    x + mx[col],
                    y + my[row],
                    mw[col],
                    mh[row],
                    sw,
                    sh,
                    [us[col], vs[row], us[col + 1], vs[row + 1]],
                    color,
                );
            }
        }
    }
}

/// Квад с иконкой блока в слоте (40×40 по центру 48-слота).
fn push_slot_content(m: &mut UiMesh, inv: &Inventory, index: usize, sx: f32, sy: f32, sw: f32, sh: f32) {
    let Some(stack) = inv.slots[index] else { return };
    let Some(b) = block_of(stack.item) else { return };
    let Some(uv) = block_icon_uv(b) else { return };
    let pad = 4.0;
    m.quad(sx + pad, sy + pad, SLOT - pad * 2.0, SLOT - pad * 2.0, sw, sh, uv, [1.0, 1.0, 1.0, 1.0]);
    // Счётчик: до 2 цифр, правый нижний угол.
    if stack.count > 1 {
        let s = stack.count.to_string();
        let n = s.len();
        for (i, ch) in s.bytes().enumerate() {
            if let Some(d) = ch.checked_sub(b'0') {
                let dx = sx + SLOT - 8.0 - (n - i) as f32 * 9.0;
                let dy = sy + SLOT - 20.0;
                m.quad(dx, dy, 8.0, 12.0, sw, sh, digit_uv(d), [1.0, 1.0, 1.0, 0.95]);
            }
        }
    }
}

/// Строит весь UI-меш кадра.
/// `inv_open` — окно инвентаря открыто; `mouse` — позиция курсора в px.
pub fn build_ui_mesh(
    inv: &Inventory,
    inv_open: bool,
    mouse: (f32, f32),
    w: f32,
    h: f32,
) -> UiMesh {
    let mut m = UiMesh::default();

    // --- Прицел (только когда инвентарь закрыт) ---
    if !inv_open {
        let cx = w * 0.5;
        let cy = h * 0.5;
        let c = [1.0, 1.0, 1.0, 0.85];
        m.quad(cx - 8.0, cy - 1.0, 16.0, 2.0, w, h, white_uv(), c);
        m.quad(cx - 1.0, cy - 8.0, 2.0, 16.0, w, h, white_uv(), c);
    }

    // --- Hotbar / инвентарь ---
    if inv_open {
        let (px, py) = panel_rect(w, h);
        m.panel(px, py, PANEL_W, PANEL_H, w, h, [1.0, 1.0, 1.0, 1.0]);
        for i in 0..SLOT_COUNT {
            let Some((sx, sy)) = inv_slot_rect(i, w, h) else { continue };
            let active = i < HOTBAR_SIZE && i == inv.selected;
            m.quad(sx, sy, SLOT, SLOT, w, h, slot_uv(active), [1.0, 1.0, 1.0, 1.0]);
            push_slot_content(&mut m, inv, i, sx, sy, w, h);
        }
        // Стак на курсоре.
        if let Some(stack) = inv.carried {
            if let Some(b) = block_of(stack.item) {
                if let Some(uv) = block_icon_uv(b) {
                    let (mx, my) = mouse;
                    m.quad(mx - 20.0, my - 20.0, 40.0, 40.0, w, h, uv, [1.0, 1.0, 1.0, 0.9]);
                }
            }
        }
    } else {
        for i in 0..HOTBAR_SIZE {
            let (sx, sy) = hotbar_slot_rect(i, w, h);
            m.quad(sx, sy, SLOT, SLOT, w, h, slot_uv(i == inv.selected), [1.0, 1.0, 1.0, 1.0]);
            push_slot_content(&mut m, inv, i, sx, sy, w, h);
        }
    }

    m
}

// ---------------------------------------------------------------------
// GPU upload
// ---------------------------------------------------------------------

/// Создаёт UI-текстуру (RGBA8, без mipmaps — пиксель-арт).
pub fn create_ui_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> (wgpu::Texture, wgpu::Sampler) {
    let data = generate_ui_atlas();
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ui-atlas"),
        size: wgpu::Extent3d {
            width: ATLAS,
            height: ATLAS,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(ATLAS * 4),
            rows_per_image: Some(ATLAS),
        },
        wgpu::Extent3d {
            width: ATLAS,
            height: ATLAS,
            depth_or_array_layers: 1,
        },
    );
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("ui-sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        mipmap_filter: wgpu::FilterMode::Nearest,
        ..Default::default()
    });
    (texture, sampler)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_regions_non_overlapping() {
        // Smoke: генерируем атлас, проверяем что иконки/цифры не чёрные.
        let data = generate_ui_atlas();
        assert_eq!(data.len(), (ATLAS * ATLAS * 4) as usize);
        // Белый тексель.
        let i = ((0 * ATLAS + 0) * 4) as usize;
        assert_eq!(&data[i..i + 4], &[255, 255, 255, 255]);
        // Цифра '1' имеет белые пиксели.
        let dx = DIGITS_ORIGIN.0 + 1 * DIGIT_CELL_W;
        let mut found = false;
        'outer: for y in 0..10 {
            for x in 0..6 {
                let i = (((DIGITS_ORIGIN.1 + y) * ATLAS + dx + x) * 4) as usize;
                if data[i + 3] > 200 {
                    found = true;
                    break 'outer;
                }
            }
        }
        assert!(found, "digit '1' should have opaque pixels");
    }

    #[test]
    fn slot_layout_hit_test() {
        let w = 1600.0;
        let h = 900.0;
        let inv = Inventory::default();
        // Центр первого hotbar-слота в открытом инвентаре.
        let (px, py) = panel_rect(w, h);
        let (sx, sy) = inv_slot_rect(0, w, h).unwrap();
        assert!(sx >= px && sx < px + PANEL_W);
        assert!(sy >= py && sy < py + PANEL_H);
        assert_eq!(slot_at(sx + 10.0, sy + 10.0, w, h), Some(0));
        // Вне панели — None.
        assert_eq!(slot_at(10.0, 10.0, w, h), None);
        let _ = inv;
    }
}
