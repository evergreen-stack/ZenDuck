mod adblock;
mod app;
mod ui;

use std::error::Error;
use std::io::Write;
use std::path::PathBuf;

/// Dossier où servo-nav range ses traces : `%LOCALAPPDATA%\servo-nav` sous
/// Windows, `$XDG_STATE_HOME/servo-nav` ou `~/.local/state/servo-nav` ailleurs.
fn state_dir() -> PathBuf {
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(base).join("servo-nav");
    }
    if let Some(base) = std::env::var_os("XDG_STATE_HOME") {
        return PathBuf::from(base).join("servo-nav");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("state")
            .join("servo-nav");
    }
    std::env::temp_dir().join("servo-nav")
}

fn crash_log_path() -> PathBuf {
    state_dir().join("crash.log")
}

/// Horodatage UTC sans dépendance : la fenêtre disparaît au plantage, un
/// rapport daté à la main est plus facile à recouper avec un journal système.
fn utc_stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let days = secs / 86_400;
    let rem = secs % 86_400;

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);

    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        (rem % 3_600) / 60,
        rem % 60
    )
}

/// Écrit un rapport lisible quand le programme panique. Sans lui, une panique
/// ne laisse rien : la console se ferme avec la fenêtre et l'utilisateur ne
/// voit qu'un navigateur qui disparaît.
fn install_panic_hook() {
    let path = crash_log_path();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "emplacement inconnu".to_string());
        let message = if let Some(text) = info.payload().downcast_ref::<&str>() {
            (*text).to_string()
        } else if let Some(text) = info.payload().downcast_ref::<String>() {
            text.clone()
        } else {
            "message de panique illisible".to_string()
        };
        let thread = std::thread::current();
        let report = format!(
            "servo-nav {} — panique\n\
             date    : {}\n\
             fil     : {} ({:?})\n\
             process : {}\n\
             lieu    : {}\n\
             message : {}\n\
             \n\
             pile d'appels :\n\
             {}\n",
            env!("CARGO_PKG_VERSION"),
            utc_stamp(),
            thread.name().unwrap_or("sans nom"),
            thread.id(),
            std::process::id(),
            location,
            message,
            std::backtrace::Backtrace::force_capture(),
        );

        eprint!("{report}");
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            Ok(mut file) => {
                let _ = file.write_all(report.as_bytes());
                eprintln!("rapport écrit dans {}", path.display());
            }
            Err(error) => eprintln!("impossible d'écrire {} : {error}", path.display()),
        }
    }));
}

fn main() -> Result<(), Box<dyn Error>> {
    install_panic_hook();
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .expect("failed to install rustls crypto provider");
    // Surtout pas de `tracing_subscriber::fmt::init()` ici : servo 0.9 pose son
    // propre logger dans `Servo::setup_logging()` (log::set_boxed_logger) et
    // panique si un logger global existe déjà — « Failed to set logger » juste
    // après l'ouverture de la fenêtre. Le niveau se règle par `RUST_LOG`.
    app::run()
}
