//! Non-shipping suspended-image handoff witness. No arbitrary program or arguments.
//! The caller retains PinnedImage across creation, verification and child exit.
//! Production Job Object, restricted IPC handles and release identity are not here.
#[cfg(test)] #[path = "handoff_process.rs"] mod process;
#[cfg(test)] #[path = "handoff_tests.rs"] mod tests; #[path = "handoff_stdio.rs"] pub(crate) mod stdio;

use super::{PinnedImage, checked_open, check_ancestors, denied};
use super::identity::same_file;
#[cfg(test)] use process::Suspended;
use std::{io, path::Path};

fn revalidate(pins: &PinnedImage) -> io::Result<()> {
    let root = pins.path.parent().ok_or_else(|| denied("missing pinned root"))?;
    pins.ancestors.revalidate()?; check_ancestors(root)?;
    if !same_file(&pins.root, &checked_open(root, true)?)?
        || !same_file(&pins.image, &checked_open(&pins.path, false)?)? {
        return Err(denied("music helper path no longer resolves to held objects"));
    }
    Ok(())
}

fn check_process_image(pins: &PinnedImage, observed: &Path) -> io::Result<()> {
    let root = observed.parent().ok_or_else(|| denied("missing observed image parent"))?;
    pins.ancestors.revalidate()?; check_ancestors(root)?;
    if !same_file(&pins.root, &checked_open(root, true)?)?
        || !same_file(&pins.image, &checked_open(observed, false)?)?
        || observed.canonicalize()? != pins.path.canonicalize()? {
        return Err(denied("child image does not match the held music helper"));
    }
    Ok(())
}

#[cfg(test)] fn create(pins: &PinnedImage) -> io::Result<Suspended> {
    revalidate(pins)?;
    let process = Suspended::create(&pins.path)?;
    // No application code is resumed on an unverified image.
    check_process_image(pins, &process.image_path()?)?;
    revalidate(pins)?;
    Ok(process)
}

/// Deliberately use the real helper's rejected argv path: no pipes are
/// inherited, no WinRT session is opened. This is only an image-start witness.
#[cfg(test)] fn run_rejected_argv(pins: &PinnedImage) -> io::Result<u32> {
    let process = create(pins)?;
    let code = process.resume_and_wait()?;
    revalidate(pins)?;
    Ok(code)
}
