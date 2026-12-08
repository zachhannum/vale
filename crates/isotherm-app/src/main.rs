use clap::Parser;
use isotherm_app::app::IsothermApp;
use isotherm_app::cli::{Args, EngineArg};
use isotherm_sim::observations::Source;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let mut app = None;
    if args.has_experiments() {
        println!("{}", isotherm_app::experiments::run(&args)?);
        return Ok(());
    }
    if let Some(years) = args.run_years {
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
        let text = ran.run_years_with(
            years,
            args.grid,
            gpu.as_ref(),
            warm.as_deref(),
            args.params()?,
        )?;
        println!("{text}");
        if args.score_observations || args.score_koppen {
            let dir = isotherm_app::checks::dir(&ran.doc, args.grid);
            let (report, failures) = ran.score(
                Source::Run,
                args.score_observations,
                args.score_koppen,
                &text,
                &dir,
            )?;
            println!("{report}");
            println!("wrote the values of each cell to {}", dir.display());
            if !failures.is_empty() {
                eprintln!("{}", failures.join("\n"));
                std::process::exit(1);
            }
        }
        app = Some(ran);
    }
    if args.run_years.is_none() && args.scores() {
        let mut ran = IsothermApp::from_args(&args, None)?;
        let text = ran.diagnostic(args.grid)?;
        println!("{text}");
        let dir = isotherm_app::checks::dir(&ran.doc, args.grid).with_extension("diag");
        let (report, failures) = ran.score(
            Source::Diagnostic,
            args.score_observations,
            args.score_koppen,
            &text,
            &dir,
        )?;
        println!("{report}");
        println!("wrote the values of each cell to {}", dir.display());
        if !failures.is_empty() {
            eprintln!("{}", failures.join("\n"));
            std::process::exit(1);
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
