//! Desktop shells on Wayland can resolve an XWayland window's icon through its
//! desktop entry even when the window already supplies its own X11 icon pixels.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context as _, Result, ensure};
use gtk::glib;
use nodus_platform::app::APP_ID;

const DEBUG_ID: &str = "dev.saleem.nodus.Debug";
const TEMPLATE: &str = include_str!("../../../../packaging/linux/dev.saleem.nodus.desktop");
const ICON: &[u8] = include_bytes!("../../../../build/icon.svg");

pub(super) static APP_CLASS: LazyLock<&'static str> = LazyLock::new(|| {
    match std::env::current_exe()
        .map_err(anyhow::Error::from)
        .and_then(|exe| register(&exe, &glib::user_data_dir()))
    {
        Ok(id) => id,
        Err(err) => {
            tracing::warn!("Could not register the debug desktop icon: {err:#}");
            APP_ID
        }
    }
});

fn entry_path(path: &Path) -> Result<&str> {
    let value = path.to_str().context("desktop entries require UTF-8 paths")?;
    ensure!(
        !value.contains(['\n', '\r']),
        "desktop entry paths must fit on one line"
    );
    Ok(value)
}

fn register(exe: &Path, data: &Path) -> Result<&'static str> {
    let apps = data.join("applications");
    // Desktop Exec quoting and desktop entry string escaping are separate.
    let mut command = String::new();
    for ch in entry_path(exe)?.chars() {
        if matches!(ch, '\\' | '"' | '$' | '`') {
            command.push('\\');
        }
        command.push(ch);
    }
    let exec = format!("Exec=\"{}\"", command.replace('\\', "\\\\").replace('%', "%%"));
    let legacy = TEMPLATE.replace("Exec=/usr/bin/nodus", &exec);
    // GIO checks the executable before expanding %% in a desktop command.
    let exec = if command.contains('%') {
        exec.replacen("Exec=", "Exec=/usr/bin/env -- ", 1)
    } else {
        exec
    };
    let source = TEMPLATE.replace("Exec=/usr/bin/nodus", &exec);
    let icon_for = |id: &str| data.join(format!("icons/hicolor/scalable/apps/{id}.svg"));
    let with_icon = |entry: &str, icon: &Path| -> Result<String> {
        let path = entry_path(icon)?.replace('\\', "\\\\");
        Ok(entry.replace(&format!("\nIcon={APP_ID}\n"), &format!("\nIcon={path}\n")))
    };
    let stable = apps.join(format!("{APP_ID}.desktop"));
    let stable_icon = icon_for(APP_ID);
    let updated_source = with_icon(&source, &stable_icon)?;
    // Keep an existing source launcher's dock pin. A fresh debug install gets
    // its own desktop ID so it can coexist with the packaged app.
    let (id, entry, icon, contents) = match fs::read_to_string(&stable) {
        Ok(old) if old == legacy || old == updated_source => (APP_ID, stable, stable_icon, updated_source),
        _ => {
            let icon = icon_for(DEBUG_ID);
            let debug = source.replace("\nName=Nodus\n", "\nName=Nodus (Debug)\n").replace(
                &format!("StartupWMClass={APP_ID}"),
                &format!("StartupWMClass={DEBUG_ID}"),
            );
            let contents = with_icon(&debug, &icon)?;
            (DEBUG_ID, apps.join(format!("{DEBUG_ID}.desktop")), icon, contents)
        }
    };
    write_if_changed(&icon, ICON)?;
    write_if_changed(&entry, contents.as_bytes())?;
    Ok(id)
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<()> {
    match fs::read(path) {
        Ok(existing) if existing == bytes => return Ok(()),
        Err(err) if err.kind() != ErrorKind::NotFound => return Err(err.into()),
        _ => {}
    }
    fs::create_dir_all(path.parent().context("missing desktop directory")?)?;
    glib::file_set_contents(path, bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::gio::{DesktopAppInfo, FileIcon, prelude::*};

    #[test]
    fn a_direct_debug_launch_registers_a_resolvable_icon_and_preserves_other_launchers() {
        let temp = tempfile::tempdir().unwrap();
        let exe = temp.path().join("Nodus 100% $debug");
        std::os::unix::fs::symlink("/bin/true", &exe).unwrap();
        let apps = temp.path().join("applications");
        fs::create_dir(&apps).unwrap();
        let stable = apps.join(format!("{APP_ID}.desktop"));
        fs::write(&stable, TEMPLATE).unwrap();

        assert_eq!(register(&exe, temp.path()).unwrap(), DEBUG_ID);
        assert_eq!(fs::read_to_string(stable).unwrap(), TEMPLATE);
        let app = DesktopAppInfo::from_filename(apps.join(format!("{DEBUG_ID}.desktop"))).unwrap();
        assert_eq!(app.startup_wm_class().unwrap(), DEBUG_ID);
        let icon = app.icon().unwrap().downcast::<FileIcon>().unwrap();
        assert_eq!(fs::read(icon.file().path().unwrap()).unwrap(), ICON);
    }

    #[test]
    fn a_previously_registered_debug_binary_keeps_its_desktop_id() {
        let temp = tempfile::tempdir().unwrap();
        let apps = temp.path().join("applications");
        let stable = apps.join(format!("{APP_ID}.desktop"));
        fs::create_dir(&apps).unwrap();
        let exe = Path::new("/repo/target/debug/nodus");
        let old = TEMPLATE.replace("Exec=/usr/bin/nodus", "Exec=\"/repo/target/debug/nodus\"");
        fs::write(&stable, old).unwrap();
        assert_eq!(register(exe, temp.path()).unwrap(), APP_ID);
        let updated = fs::read_to_string(&stable).unwrap();
        assert!(updated.contains(&format!("Icon={}/icons/", temp.path().display())));
        assert_eq!(register(exe, temp.path()).unwrap(), APP_ID);
        assert!(!apps.join(format!("{DEBUG_ID}.desktop")).exists());
    }
}
