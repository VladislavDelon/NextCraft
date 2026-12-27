# Stage E2 — Block System, World Interaction & Player Inventory

Дата: продолжение после E1.1 (`da4d803`) и L20 (`71ffba0`).

## Что было до этапа

- Реестр блоков: 9 блоков (air, grass, dirt, stone, sand, log, leaves,
  planks, snow) + bedrock; цветные грани без текстур на новых блоках.
- Взаимодействие уже существовало: Amanatides–Woo raycast (REACH=6),
  ЛКМ ломание / ПКМ установка, фиксированный хотбар из 9 блоков,
  pointer lock. Инвентаря, HUD и предметов не было — установленный
  блок не тратился, сломанный не давал дропа.
- Сохранения: NCE1-чанки (block edits), `player.json` (pos/yaw/pitch/fly).

## Что реализовано

### 1. Block Registry (`src/block.rs`)

- 14 блоков: добавлены COBBLESTONE, GRAVEL, GLASS, WATER.
- `BlockDef`: name, kind (Natural/Building/Liquid/Decorative), цвета
  граней, breakable, placeable, collides, occludes, cull_same,
  hardness, stack_size.
- `face_hidden(id, nid)` — единый предикат кулинга: грань скрыта
  непрозрачным соседом или «той же» прозрачной гранью
  (glass↔glass, water↔water). Используется обоими мешерами.
- `is_solid = collides`: вода проходима и не коллидирует; стекло —
  твёрдое, но не occludes (видны грани соседей).
- Стекло/вода получили alpha-тайлы в атласе (alpha 72/150) и
  ALPHA_BLENDING в render pipeline.

### 2. Texture Atlas (`src/atlas.rs`)

- `LAYERS` 32 → 48; процедурные тайлы для новых блоков
  (cobblestone-ячейки, gravel-пятна, glass-блик, water-волны).
- `tile_alpha(id)` — прозрачность по id блока.

### 3. Item System (`src/items.rs`)

- `ItemId = u16`: 1..255 — блочные предметы (id == block id),
  256+ зарезервировано под инструменты/еду (E3+).
- `ItemDef` (name, kind, stack_size), `ItemStack` (item, count,
  max_stack/free_space). `item_of_block`/`block_of` маппинг.

### 4. Inventory (`src/inventory.rs`)

- 36 слотов: 9 hotbar (0..8) + 27 main (9..35), carried-стак на курсоре.
- `creative_fill()` — все placeable-блоки по полному стеку, остальные
  слоты добиты камнем (прототип-режим «креатив»).
- Операции: `add` (merge + пустые слоты, возвращает остаток),
  `consume_selected`, `click` (ЛКМ — взять/положить целый стак,
  ПКМ — половина/один), `drop_selected`/`drop_carried`, `select`,
  `cycle` (колесо).
- JSON persistence: `inventory.json` в корне мира (слоты, selected,
  carried). Старые миры без файла → creative_fill (обратная
  совместимость, миграция не нужна).

### 5. World Interaction (`src/app.rs`)

- ЛКМ: raycast → breakable? → `set_block(AIR)` → предмет в инвентарь;
  при переполнении — `Drops::spawn` в точке блока.
- ПКМ: `inventory.selected_block()` (только placeable) → проверки
  (дальность, пересечение с AABB игрока, клетка свободна) →
  `set_block` + `consume_selected(1)` — только при успехе.
- `set_block` уже помечал chunk dirty + соседей на границах —
  ремеш только затронутых чанков сохранён.
- Целевая клетка для подсветки считается раз в кадр в `render()`.

### 6. HUD (`src/ui.rs`, `src/ui.wgsl`, `src/gpu.rs`)

- Отдельный UI-проход после основного: ортографические вершины в NDC,
  без depth-теста, ALPHA_BLENDING. Ёмкость буферов 4096 verts/8192 idx.
- UI-атлас 512×512 RGBA (генерируется процедурно при старте):
  slot/active-slot фоны, panel cell для 9-slice, цифры 0–9 (шрифт
  3×5), иконки всех placeable-блоков (×3 nearest из тайлов атласа),
  белый тексель.
- HUD: hotbar (9 слотов с иконками, счётчиками, выделением активного),
  прицел (2 quads), окно инвентаря (9-slice панель 496×236, 36 слотов,
  carried-стак за курсором).
- Управление: E — инвентарь (курсор освобождается, pointer unlock),
  Esc — закрыть/отпустить курсор, 1–9 — слот, колесо — цикл,
  ЛКМ/ПКМ в инвентаре — взять/положить/разделить/обменять,
  клик вне панели — бросить carried, Q — выбросить выбранный стак.

### 7. Block highlight (`src/debug.wgsl`, `gpu.rs`)

- `DebugVertex` (pos+color), LineList-пайплайн на тех же uniforms.
- 12 рёбер куба ±0.002 вокруг целевого блока, тёмный цвет 0.85 alpha,
  depth test LessEqual без записи.

### 8. Drops (`src/drops.rs`)

- `DroppedItem`: гравитация, земля через `is_solid_at`, затухание
  скорости, деспавн через 5 минут, подбор в радиусе 1.7 от глаз.
- Неперсистентны (сбрасываются при выходе) — упрощение прототипа,
  задокументировано.

## Изменённые файлы

- `src/block.rs` — реестр 14 блоков, face_hidden, collides/occludes.
- `src/atlas.rs` — LAYERS 48, новые тайлы, tile_alpha.
- `src/gpu.rs` — DebugVertex, ui/debug пайплайны, UI-буферы,
  alpha-blend у воксельного пайплайна.
- `src/app.rs` — инвентарь/drops/inv_open/mouse_pos/target_block,
  новые обработчики ввода, UI+debug проходы рендера, сохранение
  инвентаря.
- `src/main.rs` — новые модули.
- Новые: `src/items.rs`, `src/inventory.rs`, `src/drops.rs`,
  `src/ui.rs`, `src/ui.wgsl`, `src/debug.wgsl`.
- `src/world/mesh.rs`, `src/world/greedy.rs` — переведены на
  `block::face_hidden` (прозрачные блоки) ещё в начале этапа.

## Тесты

27/27 `cargo test` (было 15):

- `inventory`: merge/split, swap, add overflow, JSON roundtrip,
  consume_selected — 5 тестов.
- `items`: маппинг block↔item, лимиты стаков (стекло 16) — 2.
- `drops`: spawn + подбор — 1.
- `ui`: атлас (непрозрачные пиксели цифр), hit-test слотов — 2.
- `block`: реестр, collision/occlusion флаги, face_hidden — исправлен
  ошибочный assert (грань стекла у камня скрывается — так и задумано).
- Существующие world/save/worker/greedy тесты — без изменений, все ok.

## Benchmark (GTX 1050, 1600×900, RD8, `--bench 20`)

| Метрика | E1.1 (greedy) | E2 |
|---|---|---|
| Avg FPS | 54.2 (cold) / ~60 steady | 50.7 incl. load, ~60 steady (vsync) |
| 1% low | 51ms | 57.8ms за 20с прогон |
| RAM | ~320MB | ~345MB |
| Draw calls | ~46 | ~46 + UI pass |

Разница в пределах шума: UI-проход — десятки квадов, дропы — единицы.
Стриминг/мешинг не затронут.

## Проверки сохранений

- NCE1-чанки не менялись — старые миры грузятся как раньше.
- `inventory.json` — новый файл рядом с `world.json`; отсутствие →
  creative_fill (старые миры получают инвентарь без миграции).
- `player.json` — формат не менялся.
- Реальный прогон на существующем мире из E1.1: загрузился,
  `[player] restored position`, инвентарь создан, bench отработал.

## Известные ограничения

- Дропы не сохраняются между сессиями.
- Разрушение мгновенное — `hardness` информационное поле, анимации
  разрушения нет (E3).
- Вода ставится как обычный блок (куб), без fluid-physics.
- Инвентарь — креативный режим: нет крафта/выживания/урона инструментов.
- UI-атлас иконок: только placeable-блоки; не-блочные предметы
  (E3+) потребуют расширения сетки иконок.
- Клик ПКМ в инвентаре по полному стаку того же предмета — обмен
  (как в MC); edge-cases вроде drag-split не реализованы.

## Что дальше (рекомендации)

- E3: инструменты (ItemKind::Tool уже зарезервирован), добыча по
  hardness, крафт, еда — потребует non-block item ids (256+).
- Сохранение дропов в world-формат.
- Fluid-механика воды (текучесть, уровень).
- Texture pack/resource pack интерфейс атласа уже совместим
  архитектурно (массив слоёв + повторяющиеся UV).
