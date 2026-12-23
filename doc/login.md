# Login screens

A login screen (also called a greeter or display manager) is the program that asks who you
are and starts a desktop. Tuxplace works with all of the common ones, because it only
installs a small file that they read: `wayland-sessions/tuxplace.desktop`.

## GDM

Click your name, then the gear in the corner, and pick Tuxplace. GDM can't be themed
without replacing its own files, so I leave it alone.

## SDDM

Pick Tuxplace in the session list. SDDM themes are written in a language called QML, and I
want this project to stay in Rust, so there's no theme of our own. You can still make it fit
by using our pointer and wallpaper. Put this into `/etc/sddm.conf.d/tuxplace.conf`:

```ini
[Theme]
CursorTheme=Tuxplace
```

Most themes also let you choose a background. Ours are in `/usr/share/tuxplace/wallpapers`.

## LightDM with the GTK greeter

This one can use our GTK theme, so it matches completely:

```sh
sudo mkdir -p /etc/lightdm/lightdm-gtk-greeter.conf.d
sudo cp /usr/share/tuxplace/greeter/lightdm-gtk-greeter.conf \
    /etc/lightdm/lightdm-gtk-greeter.conf.d/50-tuxplace.conf
```

If you installed with `install.sh`, the files are in `/usr/local/share` instead, and the path
of the picture inside that file needs the same change.

## greetd and tuigreet

greetd is a tiny login program, and tuigreet is a text screen for it. This goes into
`/etc/greetd/config.toml`:

```toml
[terminal]
vt = 1

[default_session]
command = "tuigreet --time --remember --cmd tp-session"
user = "greeter"
```

On Debian the user is called `_greetd`.

## No login screen at all

Log in on a text console and type `tp-session`. That's it.
