mod browser;
mod check;
mod commands;
mod html;
mod preset;
mod project;
mod skeleton;

use browser::ImageFormat;
use clap::{Parser, Subcommand};
use std::io::Write;
use std::path::PathBuf;

use commands::Output;
use project::Project;

const EXIT_USAGE_ERROR: i32 = 2;
const EXIT_RUNTIME_ERROR: i32 = 3;

#[derive(Parser)]
#[command(
    name = "garrulous",
    version,
    about = "HTML slide deck CLI designed for AI agents"
)]
struct Cli {
    #[arg(
        short = 'C',
        long = "dir",
        global = true,
        value_name = "DIR",
        help = "Project directory (default: current; searches upward for deck.html)"
    )]
    dir: Option<PathBuf>,

    #[arg(long, global = true, help = "Print machine-readable JSON to stdout")]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Create a new slide project")]
    Init {
        #[arg(help = "Target directory (default: current directory)")]
        path: Option<PathBuf>,
        #[arg(long, help = "Deck title (default: directory name)")]
        title: Option<String>,
        #[arg(long, default_value = preset::DEFAULT, help = "Preset name (see garrulous preset list)")]
        preset: String,
    },
    #[command(about = "Create a slide from a template and register it in deck.html")]
    Add {
        #[arg(help = "Slide id (lowercase letters, digits, hyphens)")]
        id: String,
        #[arg(
            short,
            long,
            help = "Template name (preset/templates/<name>.html) [default: content]"
        )]
        template: Option<String>,
        #[arg(
            long,
            value_name = "ID",
            help = "Insert after this slide (id or number)"
        )]
        after: Option<String>,
    },
    #[command(
        about = "Move a slide within deck.html",
        group = clap::ArgGroup::new("target").required(true).multiple(false)
    )]
    Move {
        #[arg(help = "Slide to move (id or number)")]
        id: String,
        #[arg(
            long,
            value_name = "N",
            group = "target",
            help = "New position (1-based)"
        )]
        to: Option<usize>,
        #[arg(
            long,
            value_name = "ID",
            group = "target",
            help = "Place after this slide"
        )]
        after: Option<String>,
        #[arg(
            long,
            value_name = "ID",
            group = "target",
            help = "Place before this slide"
        )]
        before: Option<String>,
    },
    #[command(about = "Rename a slide, its file and its notes, keeping its position")]
    Rename {
        #[arg(help = "Slide to rename (id or number)")]
        id: String,
        #[arg(help = "New id (lowercase letters, digits, hyphens)")]
        new_id: String,
    },
    #[command(about = "Remove a slide from deck.html and delete its file and notes")]
    Remove {
        #[arg(help = "Slide to remove (id or number)")]
        id: String,
        #[arg(long, help = "Keep the slide file and notes")]
        keep_file: bool,
    },
    #[command(about = "List slides (order, layout, heading)")]
    List,
    #[command(about = "List available templates")]
    Templates,
    #[command(about = "List, save and apply presets (the preset/ directory)")]
    Preset {
        #[command(subcommand)]
        action: PresetAction,
    },
    #[command(about = "Export PDF, PNG, JPEG, contact sheets or notes")]
    Export {
        #[command(subcommand)]
        format: ExportFormat,
    },
    #[command(about = "Check for overflow, broken links, small text and more")]
    Check {
        #[arg(long = "static", help = "Run only static checks without a browser")]
        static_only: bool,
    },
    #[command(
        about = "Update tool-owned files (deck.html viewer, system CSS, AGENTS.md) and the format of slides and templates"
    )]
    Update {
        #[arg(long, help = "Only list the files that would change")]
        dry_run: bool,
    },
    #[command(about = "Print the agent guide (same as AGENTS.md)")]
    Docs,
}

#[derive(Subcommand)]
enum PresetAction {
    #[command(about = "List available presets (the built-in default + ~/.garrulous/presets)")]
    List,
    #[command(about = "Save the project's preset/ to ~/.garrulous/presets/<name>")]
    Save {
        name: String,
        #[arg(long, help = "Overwrite an existing preset")]
        force: bool,
    },
    #[command(about = "Replace the project's preset/ with a preset")]
    Apply {
        name: String,
        #[arg(long, help = "Overwrite unsaved edits")]
        force: bool,
    },
}

#[derive(Subcommand)]
enum ExportFormat {
    #[command(about = "PDF, one slide per page (default: dist/<directory name>.pdf)")]
    Pdf {
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },
    #[command(about = "Speaker notes of every slide as Markdown (default: dist/notes.md)")]
    Notes {
        #[arg(
            short,
            long,
            value_name = "FILE",
            help = "Output file, or - for stdout"
        )]
        output: Option<PathBuf>,
    },
    #[command(about = "One PNG per slide, 1920x1080 (default: dist/png/)")]
    Png {
        #[arg(
            short,
            long,
            value_name = "LIST",
            help = "Comma-separated ids or numbers"
        )]
        slides: Option<String>,
        #[arg(short, long, value_name = "DIR")]
        output: Option<PathBuf>,
    },
    #[command(
        visible_alias = "jpg",
        about = "One JPEG per slide, 1920x1080, smaller than PNG for photos (default: dist/jpeg/)"
    )]
    Jpeg {
        #[arg(
            short,
            long,
            value_name = "LIST",
            help = "Comma-separated ids or numbers"
        )]
        slides: Option<String>,
        #[arg(short, long, value_name = "DIR")]
        output: Option<PathBuf>,
        #[arg(short, long, value_name = "N", default_value_t = 90, value_parser = clap::value_parser!(u32).range(1..=100), help = "1-100")]
        quality: u32,
    },
    #[command(about = "Contact sheet PNGs, 12 slides each (default: dist/sheet/)")]
    Sheet {
        #[arg(
            short,
            long,
            value_name = "LIST",
            help = "Comma-separated ids or numbers"
        )]
        slides: Option<String>,
        #[arg(short, long, value_name = "DIR")]
        output: Option<PathBuf>,
    },
}

fn run(cli: Cli) -> anyhow::Result<Output> {
    let base = cli.dir.unwrap_or_else(|| PathBuf::from("."));
    let project = || Project::find(&base);
    match cli.command {
        Command::Init {
            path,
            title,
            preset,
        } => {
            let dir = path.map_or_else(|| base.clone(), |p| base.join(p));
            commands::init(&dir, title, &preset)
        }
        Command::Add {
            id,
            template,
            after,
        } => commands::add(&project()?, &id, template.as_deref(), after),
        Command::Move {
            id,
            to,
            after,
            before,
        } => {
            let target = match (to, after, before) {
                (Some(n), _, _) => commands::Target::Position(n),
                (_, Some(key), _) => commands::Target::After(key),
                (_, _, Some(key)) => commands::Target::Before(key),
                _ => {
                    return Err(project::usage(
                        "specify one of --to <n>, --after <id> or --before <id>",
                    ));
                }
            };
            commands::move_slide(&project()?, &id, target)
        }
        Command::Rename { id, new_id } => commands::rename_slide(&project()?, &id, &new_id),
        Command::Remove { id, keep_file } => commands::remove_slide(&project()?, &id, keep_file),
        Command::List => commands::list(&project()?),
        Command::Templates => commands::templates(&project()?),
        Command::Preset { action } => match action {
            PresetAction::List => commands::preset_list(project().ok().as_ref()),
            PresetAction::Save { name, force } => commands::preset_save(&project()?, &name, force),
            PresetAction::Apply { name, force } => {
                commands::preset_apply(&project()?, &name, force)
            }
        },
        Command::Export { format } => match format {
            ExportFormat::Notes { output } => commands::export_notes(&project()?, &base, output),
            ExportFormat::Pdf { output } => commands::export_pdf(&project()?, &base, output),
            ExportFormat::Png { slides, output } => {
                commands::export_images(&project()?, &base, ImageFormat::Png, slides, output)
            }
            ExportFormat::Jpeg {
                slides,
                output,
                quality,
            } => commands::export_images(
                &project()?,
                &base,
                ImageFormat::Jpeg { quality },
                slides,
                output,
            ),
            ExportFormat::Sheet { slides, output } => {
                commands::export_sheet(&project()?, &base, slides, output)
            }
        },
        Command::Check { static_only } => commands::check(&project()?, !static_only),
        Command::Update { dry_run } => commands::update(&project()?, dry_run),
        Command::Docs => commands::docs(),
    }
}

fn print_line(text: &str) {
    let _ = writeln!(std::io::stdout(), "{text}");
}

fn print_json(value: &serde_json::Value) {
    print_line(&serde_json::to_string_pretty(value).unwrap_or_default());
}

fn main() {
    browser::install_signal_cleanup();
    let cli = Cli::parse();
    let json = cli.json;
    let code = match run(cli) {
        Ok(output) => {
            if json {
                print_json(&output.json);
            } else if !output.human.is_empty() {
                print_line(&output.human);
            }
            output.exit
        }
        Err(error) => {
            let message = format!("{error:#}");
            if json {
                print_json(&serde_json::json!({ "ok": false, "error": message }));
            }
            let _ = writeln!(std::io::stderr(), "error: {message}");
            if error.downcast_ref::<project::UsageError>().is_some() {
                EXIT_USAGE_ERROR
            } else {
                EXIT_RUNTIME_ERROR
            }
        }
    };
    std::process::exit(code);
}
