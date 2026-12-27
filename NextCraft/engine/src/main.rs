//! NextCraft Engine — точка входа.
//!
//! Отдельный игровой runtime: winit (окно/ввод) + wgpu (рендер) +
//! собственный voxel-мир. Не зависит от Minecraft/JVM/Launcher.
//!
//! Использование:
//!   nextcraft-engine [--data-root PATH] [--world NAME]
//!                    [--render-distance N] [--bench SECONDS]
//!                    [--screenshot PATH] [--no-verbose]

mod app;
mod atlas;
mod block;
mod drops;
mod gpu;
mod inventory;
mod items;
mod player;
mod telemetry;
mod ui;
mod worker;
mod world;

use std::path::PathBuf;

pub struct Cli {
    pub data_root: PathBuf,
    pub world: String,
    pub seed: Option<u64>,
    pub render_distance: i32,
    pub bench_seconds: Option<f64>,
    pub screenshot: Option<PathBuf>,
    pub backend: Option<String>,
    pub naive_meshing: bool,
}

fn parse_args() -> Result<Cli, String> {
    let mut cli = Cli {
        // По умолчанию данные лежат рядом с exe: <exe>/data/engine,
        // чтобы лаунчер мог передать --data-root <launcher>/data/engine.
        data_root: default_data_root(),
        world: "world".to_string(),
        seed: None,
        render_distance: 8,
        bench_seconds: None,
        screenshot: None,
        backend: None,
        naive_meshing: false,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data-root" => {
                cli.data_root = PathBuf::from(args.next().ok_or("--data-root needs a path")?);
            }
            "--world" => {
                cli.world = args.next().ok_or("--world needs a name")?;
            }
            "--seed" => {
                let v = args.next().ok_or("--seed needs a value")?;
                cli.seed = Some(v.parse().map_err(|_| "bad --seed value")?);
            }
            "--render-distance" => {
                let v = args.next().ok_or("--render-distance needs a value")?;
                cli.render_distance = v.parse().map_err(|_| "bad --render-distance")?;
                if !(2..=32).contains(&cli.render_distance) {
                    return Err("--render-distance must be 2..=32".into());
                }
            }
            "--bench" => {
                let secs = args.next().ok_or("--bench needs seconds")?;
                cli.bench_seconds = Some(secs.parse().map_err(|_| "bad --bench value")?);
            }
            "--screenshot" => {
                cli.screenshot = Some(PathBuf::from(args.next().ok_or("--screenshot needs a path")?));
            }
            "--backend" => {
                cli.backend = Some(args.next().ok_or("--backend needs a value")?);
            }
            "--naive-mesh" => {
                cli.naive_meshing = true;
            }
            "--help" | "-h" => {
                println!(
                    "nextcraft-engine [--data-root PATH] [--world NAME] \
                     [--render-distance N] [--seed N] [--bench SECONDS] [--screenshot PATH] \
                     [--backend vulkan|dx12|gl|auto] [--naive-mesh]"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(cli)
}

fn default_data_root() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.join("data").join("engine")))
        .unwrap_or_else(|| PathBuf::from("data/engine"))
}

fn main() {
    let cli = match parse_args() {
        Ok(cli) => cli,
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(2);
        }
    };

    // Portable data layout under <data-root>: worlds/ saves/ config/
    // assets/ logs/ backups/ — everything stays inside the launcher folder.
    for sub in ["worlds", "saves", "config", "assets", "logs", "backups"] {
        let _ = std::fs::create_dir_all(cli.data_root.join(sub));
    }

    println!("NextCraft Engine 0.1.0 (stage L8 prototype)");
    println!("  data root:      {}", cli.data_root.display());
    println!("  world:          {}", cli.world);
    println!("  render dist:    {} chunks", cli.render_distance);

    if cli.world.is_empty()
        || cli.world.contains('/')
        || cli.world.contains('\\')
        || cli.world.contains("..")
    {
        eprintln!("error: invalid world name: {:?}", cli.world);
        std::process::exit(2);
    }
    let world_dir = cli.data_root.join("worlds").join(&cli.world);
    // --seed явно переопределяет seed в world.json (лаунчер обычно пишет
    // манифест сам при создании мира — тогда флаг не нужен).
    if let Some(seed) = cli.seed {
        let _ = std::fs::create_dir_all(&world_dir);
        let json = serde_json::json!({
            "name": cli.world,
            "seed": seed,
            "version": 1,
        });
        let _ = std::fs::write(world_dir.join("world.json"), serde_json::to_string_pretty(&json).unwrap());
    }
    let mut world = world::World::open(&world_dir, cli.world.clone())
        .unwrap_or_else(|err| {
            eprintln!("error: failed to open world: {err}");
            std::process::exit(1);
        });
    // Спавн-чанк генерируем синхронно — игрок не должен упасть сквозь
    // ещё не загруженную землю в первые кадры.
    world.insert_generated(world::ChunkPos::of_block(8, 8));

    app::run(cli, world).unwrap_or_else(|err| {
        eprintln!("fatal: {err}");
        std::process::exit(1);
    });
}
