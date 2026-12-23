//! Turns a skin into CSS, the language GTK describes looks with. Our own windows use it
//! live, and the generator saves the same thing as a theme for everyone else's GTK apps.

use std::fmt::Write;

use crate::skin::Colors;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Gtk {
    Three,
    Four,
}

/// A box that sticks out.
fn raised(c: &Colors) -> String {
    format!(
        "box-shadow: inset 1px 1px {}, inset -1px -1px {}, inset -2px -2px {};",
        c.light, c.dark, c.shadow
    )
}

/// A box that's pressed in.
fn sunken(c: &Colors) -> String {
    format!(
        "box-shadow: inset 1px 1px {}, inset -1px -1px {}, inset 2px 2px {}, inset -2px -2px {};",
        c.shadow, c.light, c.dark, c.face
    )
}

/// A flat edge that's just one pixel deep.
fn thin(first: impl std::fmt::Display, second: impl std::fmt::Display) -> String {
    format!("box-shadow: inset 1px 1px {first}, inset -1px -1px {second};")
}

pub fn build(c: &Colors, gtk: Gtk) -> String {
    let mut css = String::new();
    let mut rule = |selector: &str, body: &str| {
        writeln!(css, "{selector} {{ {body} }}").expect("writing to a string always works");
    };
    let (raised, sunken) = (raised(c), sunken(c));
    let four = gtk == Gtk::Four;
    let hover = c.face.mix(c.light, 0.25);
    let trough = c.face.mix(c.shadow, 0.35);

    rule(
        "*",
        "border-radius: 0; text-shadow: none; -gtk-icon-shadow: none; transition: none; \
         animation: none; outline-width: 0;",
    );
    rule(
        "window, dialog, .background",
        &format!("background-color: {}; color: {};", c.face, c.text),
    );
    rule(
        "window.csd, window.solid-csd, decoration",
        "box-shadow: none; margin: 0; border: none;",
    );
    rule("*:disabled", &format!("color: {};", c.disabled_text));
    rule(
        "separator",
        &format!(
            "background-color: {}; min-width: 1px; min-height: 1px;",
            c.shadow
        ),
    );
    let selected = format!(
        "background-color: {}; color: {};",
        c.selection, c.selection_text
    );
    rule("selection, *:selected", &selected);

    // Buttons
    let button = format!(
        "background-color: {}; background-image: none; color: {}; border: none; {raised} \
         padding: 4px 10px; min-height: 16px; min-width: 16px;",
        c.face, c.text
    );
    rule("button, dropdown > button, combobox button", &button);
    rule("button:hover", &format!("background-color: {hover};"));
    rule(
        "button:active, button:checked",
        &format!(
            "{sunken} background-color: {}; padding: 5px 9px 3px 11px;",
            c.face
        ),
    );
    rule(
        "button:disabled",
        &format!("color: {}; background-color: {};", c.disabled_text, c.face),
    );
    rule(
        "button:focus, button:focus-visible",
        &format!("outline: 1px dotted {}; outline-offset: -5px;", c.text),
    );
    rule(
        "button.flat",
        "box-shadow: none; background-color: transparent;",
    );
    rule(
        "button.flat:hover",
        &format!("{} background-color: {};", thin(c.light, c.shadow), c.face),
    );
    rule(
        "button.flat:active, button.flat:checked",
        &thin(c.shadow, c.light),
    );
    rule(
        "button.suggested-action, button.default",
        "font-weight: bold;",
    );

    // Fields
    let field = format!(
        "background-color: {}; background-image: none; color: {}; border: none; {sunken} \
         caret-color: {}; padding: 3px 6px; min-height: 18px;",
        c.field, c.text, c.text
    );
    rule("entry, spinbutton, textview, .field", &field);
    rule(
        "entry:disabled, spinbutton:disabled",
        &format!("background-color: {};", c.face),
    );
    rule("spinbutton button", "padding: 0 4px;");
    rule("spinbutton entry, spinbutton text", "box-shadow: none;");
    rule(
        "textview text",
        &format!("background-color: {}; color: {};", c.field, c.text),
    );
    rule("textview", "padding: 4px;");
    let frame = format!("border: none; padding: 2px; {}", thin(c.shadow, c.light));
    rule("frame > border, frame", &frame);
    rule(
        "scrolledwindow.frame, .sunken",
        &format!("{sunken} padding: 2px;"),
    );

    // Lists
    let view = format!("background-color: {}; color: {};", c.field, c.text);
    rule(
        "list, listview, columnview, treeview, iconview, .view, flowbox",
        &view,
    );
    rule(
        "row, listview > row, columnview > listview > row",
        "padding: 1px 2px; min-height: 18px;",
    );
    rule(
        "row:selected, listview > row:selected, treeview.view:selected",
        &selected,
    );
    rule(
        "columnview > header > button, treeview header button",
        &format!(
            "{raised} background-color: {}; font-weight: normal; padding: 2px 6px;",
            c.face
        ),
    );

    rule("columnview cell", "padding: 1px 6px;");

    // Check boxes and radio buttons
    let check = format!(
        "background-color: {}; background-image: none; color: {}; border: none; {sunken} \
         min-width: 13px; min-height: 13px; margin-right: 6px; padding: 1px;",
        c.field, c.text
    );
    rule("check, radio", &check);
    rule("radio", "border-radius: 8px;");
    rule(
        "check:checked",
        "-gtk-icon-source: -gtk-icontheme('object-select-symbolic');",
    );
    rule(
        "radio:checked",
        &format!(
            "background-image: radial-gradient(circle, {} 0%, {} 32%, {} 38%);",
            c.text, c.text, c.field
        ),
    );
    let switch = format!("background-color: {trough}; border: none; {sunken} padding: 2px;");
    rule(
        "switch",
        &format!("{switch} color: transparent; font-size: 0;"),
    );
    rule(
        "switch:checked",
        &format!("background-color: {};", c.selection),
    );
    rule(
        "switch slider, switch > slider",
        &format!(
            "background-color: {}; {raised} min-width: 18px; min-height: 14px;",
            c.face
        ),
    );

    // Sliders, bars and scroll bars
    rule(
        "scale trough, progressbar trough, levelbar trough",
        &format!(
            "background-color: {trough}; border: none; {} min-height: 6px; min-width: 6px;",
            thin(c.shadow, c.light)
        ),
    );
    rule(
        "scale highlight",
        &format!("background-color: {};", c.selection),
    );
    rule(
        "scale slider",
        &format!(
            "background-color: {}; background-image: none; border: none; {raised} \
         min-width: 12px; min-height: 20px; margin: -8px 0;",
            c.face
        ),
    );
    rule(
        "scale.vertical slider",
        "min-width: 20px; min-height: 12px; margin: 0 -8px;",
    );
    rule("progressbar trough", "min-height: 14px;");
    rule(
        "progressbar progress, levelbar block.filled",
        &format!(
            "background-color: {}; background-image: none; border: none; min-height: 14px;",
            c.selection
        ),
    );
    rule(
        "scrollbar",
        &format!("background-color: {trough}; border: none;"),
    );
    rule("scrollbar slider", &format!(
        "background-color: {}; border: none; {raised} min-width: 15px; min-height: 15px; margin: 0;",
        c.face
    ));
    rule("scrollbar.vertical slider", "min-height: 30px;");
    rule("scrollbar.horizontal slider", "min-width: 30px;");

    // Menus
    let menu = format!(
        "background-color: {}; color: {}; border: none; {raised} padding: 3px;",
        c.face, c.text
    );
    let item = "padding: 3px 18px 3px 10px; min-height: 16px;";
    for (selector, icon) in [
        ("arrow, arrow.down, arrow.bottom", "pan-down-symbolic"),
        ("arrow.up, arrow.top", "pan-up-symbolic"),
        (
            "arrow.right, modelbutton arrow, modelbutton arrow.right",
            "pan-end-symbolic",
        ),
        ("arrow.left, modelbutton arrow.left", "pan-start-symbolic"),
        ("expander", "pan-end-symbolic"),
        ("expander:checked", "pan-down-symbolic"),
        ("sort-indicator.ascending", "pan-up-symbolic"),
        ("sort-indicator.descending", "pan-down-symbolic"),
    ] {
        rule(
            selector,
            &format!(
                "-gtk-icon-source: -gtk-icontheme('{icon}'); min-width: 12px; min-height: 12px;"
            ),
        );
    }
    if four {
        rule(
            "popover, popover.menu",
            "background: none; padding: 0; margin: 0;",
        );
        rule("popover > contents", &menu);
        rule(
            "popover > arrow",
            "background: none; border: none; min-width: 0; min-height: 0;",
        );
        rule("popover modelbutton", item);
        rule(
            "popover modelbutton:hover, popover modelbutton:selected, popover modelbutton:focus",
            &selected,
        );
        rule("popover listview", &view);
        rule(
            "menubar",
            &format!("background-color: {}; padding: 1px 2px;", c.face),
        );
    } else {
        rule("menu, .menu, .context-menu, popover", &menu);
        rule("menuitem", item);
        rule("menuitem:hover", &selected);
        rule("menubar", &format!("background-color: {};", c.face));
        rule("menubar > menuitem", "padding: 3px 8px;");
    }
    rule("menubar > item", "padding: 2px 8px;");
    rule("menubar > item:selected, menubar > item:hover", &selected);
    rule(
        "popover separator, menu separator",
        &format!(
            "background-color: {}; border-bottom: 1px solid {}; margin: 3px 2px;",
            c.shadow, c.light
        ),
    );
    rule("tooltip, tooltip.background, tooltip > contents", &format!(
        "background-color: {}; color: {}; border: 1px solid {}; padding: 2px 4px; box-shadow: none;",
        c.help, c.help_text, c.dark
    ));

    // Bars and tabs
    rule(
        "headerbar, .titlebar, toolbar, actionbar > revealer > box",
        &format!(
            "background-color: {}; background-image: none; color: {}; border: none; {} \
         min-height: 26px; padding: 2px 4px;",
            c.face,
            c.text,
            thin(c.light, c.shadow)
        ),
    );
    rule(
        "notebook > header",
        &format!("background-color: {}; border: none; padding: 2px;", c.face),
    );
    rule(
        "notebook > header tab",
        &format!(
            "background-color: {}; border: none; {raised} padding: 3px 10px;",
            c.face
        ),
    );
    rule(
        "notebook > header tab:checked",
        &format!("background-color: {hover}; font-weight: bold;"),
    );
    rule(
        "notebook > stack",
        &format!("background-color: {}; {raised}", c.face),
    );

    // Apps look these up by name.
    for (name, color) in [
        ("theme_bg_color", c.face),
        ("theme_fg_color", c.text),
        ("theme_base_color", c.field),
        ("theme_text_color", c.text),
        ("theme_selected_bg_color", c.selection),
        ("theme_selected_fg_color", c.selection_text),
        ("insensitive_bg_color", c.face),
        ("insensitive_fg_color", c.disabled_text),
        ("borders", c.shadow),
        ("window_bg_color", c.face),
        ("window_fg_color", c.text),
        ("view_bg_color", c.field),
        ("view_fg_color", c.text),
        ("headerbar_bg_color", c.face),
        ("headerbar_fg_color", c.text),
        ("popover_bg_color", c.face),
        ("popover_fg_color", c.text),
        ("card_bg_color", c.field),
        ("card_fg_color", c.text),
        ("accent_bg_color", c.selection),
        ("accent_fg_color", c.selection_text),
        ("accent_color", c.selection),
    ] {
        writeln!(css, "@define-color {name} {color};").expect("writing to a string always works");
    }
    css
}

/// The parts only our own programs have.
pub fn own_parts(c: &Colors) -> String {
    let (raised, sunken) = (raised(c), sunken(c));
    let tab = c.notebook_tab;
    format!(
        ".panel {{ background-color: {face}; {raised} }}
.sunken {{ {sunken} }}
.object {{ padding: 3px; }}
.object > label {{ padding: 1px 3px; }}
.object.shadow > label {{ color: {blue}; }}
.object.in-use > image {{ background-image: repeating-linear-gradient(45deg, {shadow} 0px, {shadow} 1px, transparent 1px, transparent 4px); }}
.object.drop-here > image, .drop-here {{ outline: 2px solid {dark}; outline-offset: -1px; }}
.marquee {{ border: 1px dotted {dark}; background-color: alpha({selection}, 0.15); }}
.toolbar {{ padding: 2px 4px; {bar} }}
.toolbar button {{ padding: 2px 4px; }}
.status-line {{ padding: 2px 6px; {bar} }}
.page {{ background-color: {field}; color: {text}; {page_edge} padding: 12px; }}
.page.plain {{ background-color: {paper}; }}
.page-title {{ font-weight: bold; }}
.major-tab {{ background-color: {tab}; color: #000000; {tab_edge} padding: 6px 10px; min-width: 76px; }}
.major-tab:checked {{ background-color: {paper}; color: {text}; font-weight: bold; padding: 6px 10px; {tab_edge} }}
.minor-tab {{ background-color: {minor}; color: #000000; padding: 3px 8px; {tab_edge} }}
.minor-tab:checked {{ background-color: {paper}; color: {text}; font-weight: bold; padding: 3px 8px; {tab_edge} }}
.center {{ padding: 1px 3px; min-height: 20px; }}
.center button {{ padding: 1px 3px; min-height: 16px; }}
.center button:active, .center button:checked {{ padding: 2px 2px 0 4px; }}
.field-box {{ background-color: {face}; {thin_in} padding: 1px 5px; }}
.center .window-tab {{ {thin_in} background-color: {face}; padding: 0 6px; }}
.center .window-tab:checked, .center .window-tab:active {{ padding: 0 6px; background-color: {paper}; font-weight: bold; }}
.center .pager-button {{ {thin_out} padding: 0 4px; min-width: 8px; }}
.center .pager-button:checked {{ padding: 0 4px; {thin_in} background-color: {paper}; }}
.pad {{ padding: 4px; }}
.pad-text {{ padding: 2px 8px; }}
.pad-text:active {{ padding: 3px 7px 1px 9px; }}
.pad-icon {{ padding: 4px 8px; {raised} }}
.pad-icon:active {{ padding: 5px 7px 3px 9px; }}
.pad-handle {{ min-width: 6px; min-height: 6px; {thin_out} }}
.drawer-tab, .drawer-tab:active {{ padding: 0; min-height: 10px; font-size: 6pt; }}
.notification {{ background-color: {face}; {raised} padding: 8px 10px; }}
.notification.critical .heading {{ color: #A00000; }}
.small-button {{ padding: 0 5px; min-height: 14px; }}
.small-button:active {{ padding: 0 5px; }}
window.see-through {{ background: none; }}
.drawer {{ padding: 2px; font-size: 9pt; }}
.help-page {{ background-color: {paper}; padding: 12px; }}
.sticky-note, .sticky-note text {{ background-color: #FFFFA8; color: #000000; box-shadow: none; }}
.dim {{ color: {disabled}; }}
.big {{ font-size: 1.6em; font-weight: bold; }}
.mono {{ font-family: Terminus, \"DejaVu Sans Mono\", monospace; }}
",
        face = c.face,
        shadow = c.shadow,
        dark = c.dark,
        selection = c.selection,
        field = c.field,
        text = c.text,
        disabled = c.disabled_text,
        blue = c.selection.mix(c.shadow, 0.3),
        paper = c.face.mix(c.field, 0.45),
        minor = tab.mix(c.face, 0.4),
        bar = thin(c.light, c.shadow),
        thin_out = thin(c.light, c.shadow),
        thin_in = thin(c.shadow, c.light),
        page_edge = thin(c.light, c.dark),
        tab_edge = format!(
            "box-shadow: inset -1px 0 {}, inset 0 1px {}, inset 0 -1px {};",
            c.dark, c.light, c.shadow
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Skin;

    #[test]
    fn braces_always_match() {
        for skin in ["skin-era3", "skin-era4"] {
            let colors = Skin::load(skin).unwrap().colors;
            for css in [
                build(&colors, Gtk::Three),
                build(&colors, Gtk::Four),
                own_parts(&colors),
            ] {
                assert_eq!(css.matches('{').count(), css.matches('}').count());
                assert!(css.contains(&colors.face.to_string()));
            }
        }
    }
}
