use clap::Parser;
use isotherm_app::app::IsothermApp;
use isotherm_app::cli::{Args, EngineArg};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let mut app = None;
    if let Some(years) = args.run_years {
        args.check_core()?;
        let mut ran = IsothermApp::from_args(&args, None)?;
        let gpu = match args.engine {
            EngineArg::Gpu => Some(
                isotherm_gpu::Gpu::new(true)
                    .ok_or("The system has no GPU adapter for the model.")?,
            ),
            EngineArg::Cpu => None,
        };
        let warm = args
            .warm_start
            .then(|| isotherm_app::warm::path(&isotherm_app::warm::dir(), &ran.doc, args.grid));
        if args.core.is_some()
            || isotherm_sim::AirKind::for_face_size(args.grid) == isotherm_sim::AirKind::Core
        {
            let core = args
                .core
                .unwrap_or_else(|| isotherm_sim::atmos::default_core(args.grid));
            println!("core {core} cells on each face");
        }
        let wall = std::time::Instant::now();
        let text =
            ran.run_years_core(years, args.grid, gpu.as_ref(), warm.as_deref(), args.core)?;
        println!("{text}");
        let parts = isotherm_sim::preview::profile::seconds();
        println!(
            "profile wall {:.2} s: {}",
            wall.elapsed().as_secs_f64(),
            isotherm_sim::preview::profile::NAMES
                .iter()
                .zip(parts)
                .map(|(n, t)| format!("{n} {t:.2} s"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        if args.score_observations || args.score_koppen {
            let dir = isotherm_app::checks::dir(&ran.doc, args.grid);
            let (report, failures) =
                ran.score(args.score_observations, args.score_koppen, &text, &dir)?;
            println!("{report}");
            println!("wrote the values of each cell to {}", dir.display());
            if !failures.is_empty() {
                eprintln!("{}", failures.join("\n"));
                std::process::exit(1);
            }
        }
        app = Some(ran);
    }
    if let Some(path) = &args.screenshot {
        let image = isotherm_app::headless::screenshot(&args, app)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        image.save(path)?;
        println!("wrote {}", path.display());
        return Ok(());
    }
    if app.is_some() {
        return Ok(());
    }
    isotherm_app::run(args)?;
    Ok(())
}
