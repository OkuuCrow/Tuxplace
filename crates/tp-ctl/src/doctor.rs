//! Checks that everything we need is installed, and says what to do if it isn't.

use std::fs;
use std::path::Path;

use tp_common::{paths, spawn};
use zbus::blocking::{fdo::DBusProxy, Connection, Proxy};

enum Health {
    Good,
    /// Something nice is missing, but the desktop works.
    Meh,
    Bad,
}

fn report(health: &Health, what: &str, advice: &str) {
    let mark = match health {
        Health::Good => " ok ",
        Health::Meh => "note",
        Health::Bad => "FAIL",
    };
    println!("[{mark}] {what}");
    if !matches!(health, Health::Good) {
        println!("       {advice}");
    }
}

fn check(good: bool, needed: bool, what: &str, advice: &str) -> bool {
    let health = match (good, needed) {
        (true, _) => Health::Good,
        (false, false) => Health::Meh,
        (false, true) => Health::Bad,
    };
    report(&health, what, advice);
    good || !needed
}

fn services(connection: zbus::Result<Connection>) -> Vec<String> {
    let names = connection.and_then(|connection| {
        let bus = DBusProxy::new(&connection)?;
        let mut names = bus.list_names()?;
        names.extend(bus.list_activatable_names()?);
        Ok(names)
    });
    names
        .map(|names| names.iter().map(ToString::to_string).collect())
        .unwrap_or_default()
}

/// Asks the portal itself. It always runs when it's installed, but it only offers screen
/// sharing if it has a helper for that.
fn can_share_screen() -> bool {
    let version = Connection::session().and_then(|connection| {
        Proxy::new(
            &connection,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.ScreenCast",
        )?
        .get_property::<u32>("version")
    });
    version.is_ok()
}

fn has_font(name: &str) -> bool {
    std::process::Command::new("fc-match")
        .args(["-f", "%{family}", name])
        .output()
        .is_ok_and(|output| String::from_utf8_lossy(&output.stdout).contains(name))
}

pub fn run() -> Result<(), String> {
    let mut fine = true;
    let mut needs = |good, what: &str, advice: &str| fine &= check(good, true, what, advice);
    let data = paths::shared_dir();
    needs(
        data.join("eras/era4.toml").is_file(),
        &format!(
            "Tuxplace's files are in {}",
            data.canonicalize()
                .unwrap_or_else(|_| data.clone())
                .display()
        ),
        "Install the package again, or set TUXPLACE_DATA_DIR.",
    );
    for program in [
        "tp-session",
        "tp-wm",
        "tp-om",
        "tp-shell",
        "tp-pad",
        "tp-center",
    ] {
        let program = spawn::own_program(program).get_program().to_owned();
        let found = Path::new(&program).is_absolute()
            || paths::find_program(&program.to_string_lossy()).is_some();
        needs(
            found,
            &format!("{} is installed", program.to_string_lossy()),
            "Install the package again.",
        );
    }
    let card = fs::read_dir("/dev/dri").is_ok_and(|mut cards| {
        cards.any(|card| {
            card.is_ok_and(|card| card.file_name().to_string_lossy().starts_with("card"))
        })
    });
    needs(
        card,
        "There's a graphics card",
        "The kernel needs a driver for it. A VM needs virtio-gpu.",
    );
    needs(
        ["/etc/pam.d", "/usr/etc/pam.d", "/usr/lib/pam.d"]
            .iter()
            .any(|dir| Path::new(dir).join("tuxplace").is_file()),
        "Lockup can check passwords",
        "/etc/pam.d/tuxplace is missing. Without it, Lockup won't start.",
    );
    let system = services(Connection::system());
    let session = services(Connection::session());
    needs(
        system.iter().any(|name| name == "org.freedesktop.login1"),
        "logind works",
        "Install systemd-logind or elogind. We need it for the screen and the keyboard.",
    );

    let nice = |good, what: &str, advice: &str| {
        check(good, false, what, advice);
    };
    for (program, what, package) in [
        ("Xwayland", "X11 apps work", "xwayland"),
        ("wpctl", "The volume can be changed", "wireplumber"),
        ("lpstat", "Printers work", "cups-client"),
        ("pkexec", "The root terminal works", "polkit or pkexec"),
        (
            "gsettings",
            "GTK apps follow the era",
            "glib2 tools and gsettings-desktop-schemas",
        ),
        ("xdg-open", "Links open", "xdg-utils"),
    ] {
        let found = paths::find_program(program).is_some();
        nice(found, what, &format!("Install {package}."));
    }
    let terminal = spawn::terminal(&[]);
    nice(
        terminal
            .first()
            .is_some_and(|name| paths::find_program(name).is_some()),
        "There's a terminal",
        "Install foot, or set TERMINAL.",
    );
    for (name, what, package) in [
        (
            "org.freedesktop.UDisks2",
            "USB sticks can be mounted",
            "udisks2",
        ),
        ("org.freedesktop.UPower", "The battery shows up", "upower"),
        (
            "org.freedesktop.NetworkManager",
            "Networks can be changed",
            "NetworkManager and turn it on",
        ),
        (
            "org.freedesktop.Accounts",
            "User accounts show up",
            "accountsservice",
        ),
        ("org.bluez", "Bluetooth works", "bluez"),
    ] {
        nice(
            system.iter().any(|other| other == name),
            what,
            &format!("Install {package}."),
        );
    }
    if session.is_empty() {
        nice(
            false,
            "The session D-Bus works",
            "I can only check that inside the desktop, so try again there.",
        );
    } else {
        nice(
            can_share_screen(),
            "Apps can share the screen",
            "Install xdg-desktop-portal, xdg-desktop-portal-gtk and xdg-desktop-portal-wlr.",
        );
    }
    nice(
        has_font("Nimbus Sans") || has_font("Liberation Sans"),
        "The right fonts are here",
        "Install Nimbus Sans (urw-base35) or Liberation Sans.",
    );
    if fine {
        println!("\nLooks good!");
        Ok(())
    } else {
        Err("something important is missing, see above".into())
    }
}
