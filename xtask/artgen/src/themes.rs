//! Themes for other people's apps: CSS for GTK 3 and 4, and a Kvantum theme plus a plain
//! style sheet for Qt. The colors come straight from our skins.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use tp_common::css::{build, Gtk};
use tp_common::skin::Colors;
use tp_common::{Color, Skin};

use crate::Done;

/// One stretchy box for Kvantum. It cuts every box into a middle, four edges and four
/// corners, and finds them by their names.
fn kvantum_box(svg: &mut String, name: &str, y: &mut i32, fill: Color, edges: [Color; 4]) {
    let [light, inner_light, inner_dark, dark] = edges;
    let mut part = |suffix: &str,
                    x: i32,
                    w: i32,
                    h: i32,
                    shapes: &[(i32, i32, i32, i32, Color)]| {
        let id = if suffix.is_empty() {
            name.to_owned()
        } else {
            format!("{name}-{suffix}")
        };
        writeln!(svg, "<g id=\"{id}\"><rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"{fill}\"/>")
            .expect("writing to a string always works");
        for (dx, dy, w, h, color) in shapes {
            writeln!(
                svg,
                "<rect x=\"{}\" y=\"{}\" width=\"{w}\" height=\"{h}\" fill=\"{color}\"/>",
                x + dx,
                *y + dy
            )
            .expect("writing to a string always works");
        }
        svg.push_str("</g>\n");
    };
    part("", 0, 20, 20, &[]);
    part(
        "top",
        24,
        20,
        2,
        &[(0, 0, 20, 1, light), (0, 1, 20, 1, inner_light)],
    );
    part(
        "bottom",
        48,
        20,
        2,
        &[(0, 0, 20, 1, inner_dark), (0, 1, 20, 1, dark)],
    );
    part(
        "left",
        72,
        2,
        20,
        &[(0, 0, 1, 20, light), (1, 0, 1, 20, inner_light)],
    );
    part(
        "right",
        78,
        2,
        20,
        &[(0, 0, 1, 20, inner_dark), (1, 0, 1, 20, dark)],
    );
    part(
        "topleft",
        84,
        2,
        2,
        &[(0, 0, 2, 1, light), (0, 0, 1, 2, light)],
    );
    part(
        "topright",
        90,
        2,
        2,
        &[(0, 0, 1, 1, light), (1, 0, 1, 2, dark)],
    );
    part(
        "bottomleft",
        96,
        2,
        2,
        &[(0, 0, 1, 1, light), (0, 1, 2, 1, dark)],
    );
    part(
        "bottomright",
        102,
        2,
        2,
        &[(0, 1, 2, 1, dark), (1, 0, 1, 2, dark)],
    );
    *y += 26;
}

fn arrow(svg: &mut String, name: &str, y: &mut i32, color: Color, points: &str) {
    writeln!(
        svg,
        "<g id=\"{name}\" transform=\"translate(0,{y})\"><rect width=\"10\" height=\"10\" fill=\"none\"/><polygon points=\"{points}\" fill=\"{color}\"/></g>"
    )
    .expect("writing to a string always works");
    *y += 14;
}

fn kvantum_svg(c: &Colors) -> String {
    let mut svg = String::new();
    let mut y = 0;
    let raised = [c.light, c.face, c.shadow, c.dark];
    let sunken = [c.shadow, c.dark, c.face, c.light];
    let flat = [c.face; 4];
    let hover = c.face.mix(c.light, 0.25);
    for (base, up, down, field) in [
        ("button", raised, sunken, c.face),
        ("lineedit", sunken, sunken, c.field),
        ("group", raised, raised, c.face),
        ("tab", raised, raised, c.face),
        ("slider", raised, sunken, c.face),
        ("grip", raised, sunken, c.face),
        ("progress", sunken, sunken, c.face),
        ("bar", flat, flat, c.selection),
        ("menu", raised, raised, c.face),
        ("menuitem", flat, flat, c.selection),
        ("header", raised, sunken, c.face),
        ("item", flat, flat, c.field),
        ("tooltip", [c.dark; 4], [c.dark; 4], c.help),
        ("toolbar", raised, raised, c.face),
    ] {
        for (state, edges) in [
            ("normal", up),
            ("focused", up),
            ("pressed", down),
            ("toggled", down),
        ] {
            let chosen = base == "item" && state != "normal" || base == "bar" || base == "menuitem";
            let fill = match state {
                _ if chosen => c.selection,
                "focused" if field == c.face => hover,
                _ => field,
            };
            let edges = if chosen { [fill; 4] } else { edges };
            kvantum_box(&mut svg, &format!("{base}-{state}"), &mut y, fill, edges);
        }
    }
    for (way, points) in [
        ("up", "5,2 9,8 1,8"),
        ("down", "1,2 9,2 5,8"),
        ("left", "2,5 8,1 8,9"),
        ("right", "2,1 8,5 2,9"),
    ] {
        for state in ["normal", "focused", "pressed", "toggled"] {
            arrow(
                &mut svg,
                &format!("arrow-{way}-{state}"),
                &mut y,
                c.text,
                points,
            );
        }
    }
    for (kind, mark) in [
        ("checkbox", "2,5 4,7 8,2 8,4 4,9 2,7"),
        ("radio", "3,5 5,3 7,5 5,7"),
    ] {
        for state in ["normal", "focused", "pressed", "toggled"] {
            for checked in [false, true] {
                let end = if checked { "-checked" } else { "" };
                writeln!(
                    svg,
                    "<g id=\"{kind}{end}-{state}\" transform=\"translate(0,{y})\"><rect width=\"11\" height=\"11\" fill=\"{}\"/><rect x=\"1\" y=\"1\" width=\"9\" height=\"9\" fill=\"{}\"/>{}</g>",
                    c.shadow,
                    c.field,
                    if checked { format!("<polygon points=\"{mark}\" fill=\"{}\"/>", c.text) } else { String::new() }
                )
                .expect("writing to a string always works");
                y += 15;
            }
        }
    }
    format!("<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"120\" height=\"{y}\">\n{svg}</svg>\n")
}

fn kvantum_config(c: &Colors) -> String {
    let mut text = format!(
        "[%General]
author=Tuxplace
comment=Gray boxes with hard edges
composite=false
animate_states=false
menu_shadow_depth=0
tooltip_shadow_depth=0
scroll_width=16
scroll_arrows=true
slider_width=6
slider_handle_width=12
slider_handle_length=20
check_size=13
progressbar_thickness=14
menubar_mouse_tracking=true
combo_as_lineedit=true
button_contents_shift=true
layout_spacing=6
layout_margin=8

[GeneralColors]
window.color={face}
base.color={field}
alt.base.color={field}
button.color={face}
light.color={light}
mid.light.color={face}
dark.color={shadow}
mid.color={shadow}
highlight.color={selection}
inactive.highlight.color={shadow}
text.color={text}
window.text.color={text}
button.text.color={text}
disabled.text.color={disabled}
tooltip.text.color={help_text}
highlight.text.color={selection_text}
link.color={selection}

",
        face = c.face,
        field = c.field,
        light = c.light,
        shadow = c.shadow,
        selection = c.selection,
        text = c.text,
        disabled = c.disabled_text,
        help_text = c.help_text,
        selection_text = c.selection_text,
    );
    let chosen = format!(
        "text.focus.color={0}\ntext.press.color={0}\ntext.toggle.color={0}\n",
        c.selection_text
    );
    // Section, element, room for text, and anything extra.
    for (section, element, margin, extra) in [
        ("PanelButtonCommand", "button", 4, ""),
        ("PanelButtonTool", "button", 3, ""),
        ("ToolbarButton", "button", 3, ""),
        ("Dock", "group", 2, ""),
        ("DockTitle", "header", 2, ""),
        ("IndicatorSpinBox", "button", 2, "indicator.element=arrow\n"),
        (
            "RadioButton",
            "radio",
            2,
            "interior.element=radio\nframe=false\n",
        ),
        (
            "CheckBox",
            "checkbox",
            2,
            "interior.element=checkbox\nframe=false\n",
        ),
        ("GenericFrame", "lineedit", 1, "interior=false\n"),
        ("LineEdit", "lineedit", 3, ""),
        ("ComboBox", "lineedit", 3, "indicator.element=arrow\n"),
        ("DropDownButton", "button", 2, "indicator.element=arrow\n"),
        ("HeaderSection", "header", 3, "indicator.element=arrow\n"),
        ("Tab", "tab", 5, ""),
        ("TabFrame", "group", 2, ""),
        ("GroupBox", "group", 4, "interior=false\n"),
        ("SizeGrip", "grip", 0, ""),
        ("Slider", "progress", 0, ""),
        ("SliderCursor", "slider", 0, ""),
        ("Scrollbar", "button", 0, "indicator.element=arrow\n"),
        ("ScrollbarSlider", "grip", 0, ""),
        ("ScrollbarGroove", "progress", 0, "frame=false\n"),
        ("Progressbar", "progress", 1, ""),
        ("ProgressbarContents", "bar", 0, "frame=false\n"),
        ("Menu", "menu", 2, ""),
        ("MenuItem", "menuitem", 3, "indicator.element=arrow\n"),
        ("MenuBar", "toolbar", 0, "frame=false\n"),
        ("MenuBarItem", "menuitem", 3, ""),
        ("Toolbar", "toolbar", 1, ""),
        ("ItemView", "item", 2, "indicator.element=arrow\n"),
        ("ToolTip", "tooltip", 3, ""),
        ("Focus", "item", 0, "interior=false\nframe=false\n"),
    ] {
        writeln!(
            text,
            "[{section}]\nframe=true\ninterior=true\nframe.element={element}\ninterior.element={element}\nframe.top=2\nframe.bottom=2\nframe.left=2\nframe.right=2\ntext.margin={}\ntext.margin.left={margin}\ntext.margin.right={margin}\ntext.margin.top=1\ntext.margin.bottom=1\ntext.normal.color={}\n{}{extra}",
            u8::from(margin > 0),
            c.text,
            if matches!(element, "menuitem" | "item") { chosen.as_str() } else { "" },
        )
        .expect("writing to a string always works");
    }
    text
}

fn qss(c: &Colors) -> String {
    let border = |a: Color, b: Color| {
        format!("border-style: solid; border-width: 2px; border-color: {a} {b} {b} {a};")
    };
    let (raised, sunken) = (border(c.light, c.shadow), border(c.shadow, c.light));
    let (face, field, text) = (c.face, c.field, c.text);
    let selected = format!("background: {}; color: {};", c.selection, c.selection_text);
    format!(
        "/* For Qt apps on systems without Kvantum. Use it with: qt5ct, qt6ct, or app -stylesheet */
* {{ color: {text}; }}
QWidget {{ background: {face}; }}
*:disabled {{ color: {disabled}; }}
QPushButton, QToolButton, QComboBox::drop-down, QHeaderView::section, QTabBar::tab {{ background: {face}; {raised} padding: 3px 8px; }}
QPushButton:pressed, QPushButton:checked, QToolButton:pressed, QToolButton:checked {{ {sunken} }}
QPushButton:default {{ font-weight: bold; }}
QLineEdit, QTextEdit, QPlainTextEdit, QSpinBox, QComboBox, QAbstractItemView, QProgressBar {{ background: {field}; {sunken} }}
QAbstractItemView::item:selected, QMenu::item:selected, QMenuBar::item:selected {{ {selected} }}
QMenu {{ background: {face}; {raised} }}
QMenu::item {{ padding: 3px 20px; }}
QMenu::separator {{ height: 1px; background: {shadow}; margin: 3px; }}
QProgressBar::chunk {{ background: {selection}; }}
QTabBar::tab:selected {{ font-weight: bold; }}
QTabWidget::pane, QGroupBox {{ {raised} }}
QScrollBar {{ background: {trough}; }}
QScrollBar:vertical {{ width: 16px; }}
QScrollBar:horizontal {{ height: 16px; }}
QScrollBar::handle {{ background: {face}; {raised} min-height: 24px; min-width: 24px; }}
QToolTip {{ background: {help}; color: {help_text}; border: 1px solid {dark}; }}
QCheckBox::indicator, QRadioButton::indicator {{ background: {field}; {sunken} width: 11px; height: 11px; }}
QCheckBox::indicator:checked, QRadioButton::indicator:checked {{ background: {selection}; }}
",
        disabled = c.disabled_text,
        shadow = c.shadow,
        selection = c.selection,
        trough = face.mix(c.shadow, 0.35),
        help = c.help,
        help_text = c.help_text,
        dark = c.dark,
    )
}

pub fn write(dir: &Path) -> Done {
    for (theme, skin) in [("Tuxplace", "skin-era4"), ("TuxplaceEra3", "skin-era3")] {
        let colors = Skin::load(skin)?.colors;
        let home = dir.join(theme);
        for (folder, gtk) in [("gtk-3.0", Gtk::Three), ("gtk-4.0", Gtk::Four)] {
            fs::create_dir_all(home.join(folder))?;
            fs::write(home.join(folder).join("gtk.css"), build(&colors, gtk))?;
        }
        let index = format!(
            "[Desktop Entry]\nType=X-GNOME-Metatheme\nName={theme}\nComment=Gray boxes with hard edges\n\n[X-GNOME-Metatheme]\nGtkTheme={theme}\nIconTheme={theme}\nCursorTheme=Tuxplace\n"
        );
        fs::write(home.join("index.theme"), index)?;
        let kvantum = dir.join("kvantum").join(theme);
        fs::create_dir_all(&kvantum)?;
        fs::write(kvantum.join(format!("{theme}.svg")), kvantum_svg(&colors))?;
        fs::write(
            kvantum.join(format!("{theme}.kvconfig")),
            kvantum_config(&colors),
        )?;
        fs::create_dir_all(dir.join("qss"))?;
        fs::write(dir.join("qss").join(format!("{theme}.qss")), qss(&colors))?;
    }
    println!("GTK, Kvantum and Qt themes");
    Ok(())
}
