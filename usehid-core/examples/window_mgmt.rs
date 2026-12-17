//! Example: native window management.
//!
//! With no arguments this only lists windows. Other subcommands intentionally
//! change desktop state and must be selected explicitly.

use std::error::Error as StdError;
use usehid::{Error, WindowTarget};

fn target(id: Option<String>) -> usehid::Result<WindowTarget> {
    let id = id.ok_or_else(|| Error::InvalidAction("A native window ID is required".into()))?;
    WindowTarget::new(Some(id), None)
}

fn main() -> Result<(), Box<dyn StdError>> {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_else(|| "list".into());

    match command.as_str() {
        "list" => {
            for window in usehid::list_windows()? {
                println!(
                    "{} | {} | {} | ({}, {}) {}x{}",
                    window.id,
                    window.app,
                    window.title,
                    window.bounds.x,
                    window.bounds.y,
                    window.bounds.width,
                    window.bounds.height
                );
            }
        }
        "focus" => usehid::focus_window(&target(args.next())?)?,
        "minimize" => usehid::minimize_window(&target(args.next())?)?,
        "maximize" => usehid::maximize_window(&target(args.next())?)?,
        "close" => usehid::close_window(&target(args.next())?)?,
        "move" => {
            let target = target(args.next())?;
            let x = args
                .next()
                .ok_or_else(|| Error::InvalidAction("Missing x coordinate".into()))?
                .parse()?;
            let y = args
                .next()
                .ok_or_else(|| Error::InvalidAction("Missing y coordinate".into()))?
                .parse()?;
            usehid::move_window(&target, x, y)?;
        }
        "resize" => {
            let target = target(args.next())?;
            let width = args
                .next()
                .ok_or_else(|| Error::InvalidAction("Missing width".into()))?
                .parse()?;
            let height = args
                .next()
                .ok_or_else(|| Error::InvalidAction("Missing height".into()))?
                .parse()?;
            usehid::resize_window(&target, width, height)?;
        }
        _ => {
            return Err(Error::InvalidAction(
                "Usage: window_mgmt [list | focus ID | minimize ID | maximize ID | close ID | move ID X Y | resize ID WIDTH HEIGHT]"
                    .into(),
            )
            .into());
        }
    }
    Ok(())
}
