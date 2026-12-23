Name:           tuxplace
Version:        0.1.0
Release:        1%{?dist}
Summary:        A desktop where everything is an object
License:        GPL-3.0-or-later AND CC-BY-SA-4.0 AND CC0-1.0
URL:            https://github.com/OkuuCrow/Tuxplace
Source0:        %{name}-%{version}.tar.gz
# Every Rust crate we use, made by `cargo xtask package`
Source1:        %{name}-%{version}-vendor.tar.xz

BuildRequires:  cargo >= 1.85
BuildRequires:  clang-devel
BuildRequires:  dbus-devel
BuildRequires:  gcc
BuildRequires:  gtk4-devel >= 4.18
BuildRequires:  gtk4-layer-shell-devel
BuildRequires:  libdrm-devel
BuildRequires:  libinput-devel
BuildRequires:  libseat-devel
BuildRequires:  libxkbcommon-devel
BuildRequires:  mesa-libEGL-devel
BuildRequires:  mesa-libgbm-devel
BuildRequires:  pam-devel
BuildRequires:  pixman-devel
BuildRequires:  pkgconf-pkg-config
BuildRequires:  rust >= 1.85
BuildRequires:  systemd-devel
BuildRequires:  wayland-devel

Requires:       adwaita-icon-theme
Requires:       dbus-daemon
Requires:       fontconfig
Requires:       glib2
Requires:       gsettings-desktop-schemas
Requires:       hicolor-icon-theme
Requires:       libglvnd-egl
Requires:       libglvnd-gles
Requires:       mesa-dri-drivers
Requires:       polkit
Requires:       urw-base35-nimbus-sans-fonts
Requires:       xdg-utils
Recommends:     NetworkManager-wifi
Recommends:     accountsservice
Recommends:     bluez
Recommends:     cups-client
Recommends:     dejavu-sans-fonts
Recommends:     foot
Recommends:     kvantum
Recommends:     kvantum-qt5
Recommends:     liberation-sans-fonts
Recommends:     pipewire-pulseaudio
Recommends:     terminus-fonts
Recommends:     udisks2
Recommends:     upower
Recommends:     wireplumber
Recommends:     xdg-desktop-portal-gtk
Recommends:     xdg-desktop-portal-wlr
Recommends:     xdg-user-dirs
Recommends:     xorg-x11-server-Xwayland

%description
Tuxplace is a complete desktop for Wayland with chunky gray windows, crisp little
icons and no animations. Folders, printers, the clock and even the shredder are
objects that you can drag around, and each one has a settings notebook.

It comes with two looks, and you can switch between them while your apps stay open.

%prep
%autosetup -a 1
mkdir -p cargo
cp vendor/cargo-config.toml cargo/config.toml

%build
export CARGO_HOME=$PWD/cargo CARGO_TARGET_DIR=$PWD/target
export RUSTFLAGS="%{?build_rustflags}"
cargo build --release --locked

%install
CARGO_TARGET_DIR=$PWD/target target/release/xtask install --no-build --prefix %{_prefix} --destdir %{buildroot}

%check
export CARGO_HOME=$PWD/cargo CARGO_TARGET_DIR=$PWD/target
export RUSTFLAGS="%{?build_rustflags}"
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

%changelog
* Wed Dec 23 2026 Tuxplace contributors <tuxplace@localhost> - 0.1.0-1
- First release
