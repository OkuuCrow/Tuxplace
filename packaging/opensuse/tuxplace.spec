#
# spec file for package tuxplace
#
# Leap 16 has no gtk4-layer-shell, so there it gets built in and only we use it.
%if 0%{?suse_version} < 1699
%bcond_without bundled_layer_shell
%else
%bcond_with bundled_layer_shell
%endif
%define layer_shell 1.0.4
%define private_libs %{_libdir}/tuxplace

Name:           tuxplace
Version:        0.1.0
Release:        0
Summary:        A desktop where everything is an object
License:        CC-BY-SA-4.0 AND CC0-1.0 AND GPL-3.0-or-later
Group:          System/GUI/Other
URL:            https://github.com/OkuuCrow/Tuxplace
Source0:        %{name}-%{version}.tar.gz
# Every Rust crate we use, made by `cargo xtask package`
Source1:        %{name}-%{version}-vendor.tar.xz
Source2:        https://github.com/wmww/gtk4-layer-shell/archive/refs/tags/v%{layer_shell}.tar.gz
BuildRequires:  Mesa-libEGL-devel
BuildRequires:  cargo >= 1.85
BuildRequires:  clang-devel
BuildRequires:  dbus-1-devel
BuildRequires:  gcc
BuildRequires:  gtk4-devel >= 4.18
BuildRequires:  libdrm-devel
BuildRequires:  libgbm-devel
BuildRequires:  libinput-devel
BuildRequires:  libpixman-1-0-devel
BuildRequires:  libxkbcommon-devel
BuildRequires:  pam-devel
BuildRequires:  pkgconfig
BuildRequires:  rust >= 1.85
BuildRequires:  seatd-devel
BuildRequires:  systemd-devel
BuildRequires:  wayland-devel
%if %{with bundled_layer_shell}
BuildRequires:  meson
BuildRequires:  wayland-protocols-devel
Provides:       bundled(gtk4-layer-shell) = %{layer_shell}
%else
BuildRequires:  gtk4-layer-shell-devel
%endif
Requires:       Mesa-dri
Requires:       Mesa-libEGL1
Requires:       adwaita-icon-theme
Requires:       dbus-1
Requires:       fontconfig
Requires:       glib2-tools
Requires:       gsettings-desktop-schemas
Requires:       hicolor-icon-theme
Requires:       polkit
Requires:       urw-base35-fonts
Requires:       xdg-utils
Recommends:     NetworkManager
Recommends:     accountsservice
Recommends:     /usr/bin/pkexec
Recommends:     bluez
Recommends:     cups-client
Recommends:     dejavu-fonts
Recommends:     foot
Recommends:     kvantum-qt5
Recommends:     kvantum-qt6
Recommends:     liberation-fonts
Recommends:     pipewire-pulseaudio
Recommends:     terminus-bitmap-fonts
Recommends:     udisks2
Recommends:     upower
Recommends:     wireplumber
Recommends:     wpa_supplicant
Recommends:     xdg-desktop-portal-gtk
Recommends:     xdg-desktop-portal-wlr
Recommends:     xdg-user-dirs
Recommends:     xwayland
%if %{with bundled_layer_shell}
# Nobody else should think that our private copy is for them.
%global __provides_exclude_from ^%{private_libs}/.*$
%global __requires_exclude ^libgtk4-layer-shell\\.so.*$
%endif

%description
Tuxplace is a complete desktop for Wayland with chunky gray windows, crisp little
icons and no animations. Folders, printers, the clock and even the shredder are
objects that you can drag around, and each one has a settings notebook.

It comes with two looks, and you can switch between them while your apps stay open.

%prep
%autosetup -a 1
%if %{with bundled_layer_shell}
tar -xzf %{SOURCE2}
%endif
mkdir -p cargo
cp vendor/cargo-config.toml cargo/config.toml

%build
export CARGO_HOME=$PWD/cargo CARGO_TARGET_DIR=$PWD/target
%if %{with bundled_layer_shell}
meson setup layer-shell gtk4-layer-shell-%{layer_shell} --buildtype=release \
    --prefix=%{_prefix} --libdir=%{private_libs} \
    -Dexamples=false -Ddocs=false -Dtests=false -Dintrospection=false -Dvapi=false
DESTDIR=$PWD/layer-shell-root meson install -C layer-shell
export PKG_CONFIG_PATH=$PWD/layer-shell-root%{private_libs}/pkgconfig
# The .pc file talks about the final place, but for now the library is in here.
sed -i "s|^prefix=.*|prefix=$PWD/layer-shell-root%{_prefix}|; s|^libdir=.*|libdir=$PWD/layer-shell-root%{private_libs}|" $PKG_CONFIG_PATH/*.pc
export RUSTFLAGS="-C link-arg=-Wl,-rpath,%{private_libs}"
%endif
cargo build --release --locked

%install
CARGO_TARGET_DIR=$PWD/target target/release/xtask install --no-build --prefix %{_prefix} --destdir %{buildroot}
%if %{with bundled_layer_shell}
mkdir -p %{buildroot}%{private_libs}
cp -a layer-shell-root%{private_libs}/libgtk4-layer-shell.so.* %{buildroot}%{private_libs}/
%endif

%check
export CARGO_HOME=$PWD/cargo CARGO_TARGET_DIR=$PWD/target
%if %{with bundled_layer_shell}
export PKG_CONFIG_PATH=$PWD/layer-shell-root%{private_libs}/pkgconfig
export RUSTFLAGS="-C link-arg=-Wl,-rpath,%{private_libs}"
export LD_LIBRARY_PATH=$PWD/layer-shell-root%{private_libs}
%endif
cargo test --release --locked

%files
%license LICENSES/*
%doc README.md CHANGELOG.md
%{_bindir}/tp-*
%{_datadir}/tuxplace
%{_datadir}/icons/Tuxplace
%{_datadir}/icons/TuxplaceEra3
%{_datadir}/themes/Tuxplace
%{_datadir}/themes/TuxplaceEra3
%dir %{_datadir}/Kvantum
%{_datadir}/Kvantum/Tuxplace
%{_datadir}/Kvantum/TuxplaceEra3
%dir %{_datadir}/wayland-sessions
%{_datadir}/wayland-sessions/tuxplace.desktop
%dir %{_datadir}/xdg-desktop-portal
%{_datadir}/xdg-desktop-portal/tuxplace-portals.conf
%{_prefix}/lib/systemd/user/tuxplace-session.target
%{_mandir}/man1/tp-*.1*
%config(noreplace) %{_sysconfdir}/pam.d/tuxplace
%if %{with bundled_layer_shell}
%{private_libs}
%endif

%changelog
