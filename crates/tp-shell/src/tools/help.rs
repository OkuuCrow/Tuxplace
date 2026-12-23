//! The help viewer. Pages are text files in `data/help`, written in a tiny bit of Markdown:
//! headings, lists, tables, `**bold**` and `[links](tp:drives)`.

use std::fs;

use tp_common::bus::ObjectInfo;
use tp_common::i18n::tr;
use tp_common::paths;
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, glib};

/// Every page in the list on the left.
const PAGES: [(&str, &str); 5] = [
    ("welcome", "Welcome Tour"),
    ("guide", "User Guide"),
    ("keys", "Keys and Mouse"),
    ("objects", "About Objects"),
    ("license", "License"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    Heading(String, bool),
    Text(String),
    Item(String),
    Table(Vec<Vec<String>>),
}

/// Splits a page into its parts. Lines that belong together become one paragraph.
fn parse(text: &str) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    let mut fresh = true;
    for line in text.lines().map(str::trim_end) {
        if line.is_empty() {
            fresh = true;
            continue;
        }
        if let Some(words) = line.strip_prefix("## ") {
            parts.push(Part::Heading(words.into(), false));
        } else if let Some(words) = line.strip_prefix("# ") {
            parts.push(Part::Heading(words.into(), true));
        } else if let Some(words) = line.strip_prefix("- ") {
            parts.push(Part::Item(words.into()));
            fresh = false;
            continue;
        } else if let Some(row) = line.strip_prefix('|') {
            let cells: Vec<String> = row
                .trim_end_matches('|')
                .split('|')
                .map(|cell| cell.trim().to_owned())
                .collect();
            // The line below a table's header is only decoration.
            if cells.iter().all(|cell| cell.chars().all(|c| c == '-')) {
                continue;
            }
            match parts.last_mut() {
                Some(Part::Table(rows)) if !fresh => rows.push(cells),
                _ => parts.push(Part::Table(vec![cells])),
            }
            fresh = false;
            continue;
        } else {
            let words = line.trim_start();
            match parts.last_mut() {
                Some(Part::Text(text) | Part::Item(text)) if !fresh => {
                    text.push(' ');
                    text.push_str(words);
                }
                _ => parts.push(Part::Text(words.into())),
            }
            fresh = false;
            continue;
        }
        fresh = true;
    }
    parts
}

/// Turns `**bold**` and links into the markup that labels understand.
fn markup(text: &str) -> String {
    let mut result = String::new();
    let mut rest: &str = &glib::markup_escape_text(text);
    loop {
        let (bold, link) = (rest.find("**"), rest.find('['));
        match (bold, link) {
            (Some(at), other) if other.is_none_or(|other| at < other) => {
                let Some(length) = rest[at + 2..].find("**") else {
                    break;
                };
                result.push_str(&rest[..at]);
                let words = &rest[at + 2..at + 2 + length];
                result.push_str(&format!("<b>{words}</b>"));
                rest = &rest[at + 4 + length..];
            }
            (_, Some(at)) => {
                let after = &rest[at + 1..];
                let middle = after.find("](");
                let end = middle.and_then(|middle| Some(middle + after[middle..].find(')')?));
                let (Some(middle), Some(end)) = (middle, end) else {
                    break;
                };
                result.push_str(&rest[..at]);
                let (words, target) = (&after[..middle], &after[middle + 2..end]);
                result.push_str(&format!("<a href=\"{target}\">{words}</a>"));
                rest = &after[end + 1..];
            }
            _ => break,
        }
    }
    result.push_str(rest);
    result
}

fn read(name: &str) -> String {
    let path = paths::shared_dir().join("help").join(format!("{name}.md"));
    fs::read_to_string(&path)
        .unwrap_or_else(|error| format!("# Oops\n\n{}: {error}", path.display()))
}

fn label(text: &str) -> gtk::Label {
    let label = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .hexpand(true)
        .max_width_chars(60)
        .build();
    label.set_markup(&markup(text));
    label.connect_activate_link(|_, target| {
        if target.starts_with("tp:") {
            crate::actions::open(target, None);
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    label
}

fn fill(holder: &gtk::Box, text: &str) {
    while let Some(old) = holder.first_child() {
        holder.remove(&old);
    }
    for part in parse(text) {
        match part {
            Part::Heading(words, big) => {
                let label = label(&words);
                label.add_css_class(if big { "big" } else { "heading" });
                holder.append(&label);
            }
            Part::Text(words) => holder.append(&label(&words)),
            Part::Item(words) => {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                let dot = gtk::Label::new(Some("•"));
                dot.set_valign(gtk::Align::Start);
                row.append(&dot);
                row.append(&label(&words));
                holder.append(&row);
            }
            Part::Table(rows) => {
                let grid = gtk::Grid::builder()
                    .column_spacing(16)
                    .row_spacing(4)
                    .build();
                for (index, cells) in rows.iter().enumerate() {
                    for (column, cell) in cells.iter().enumerate() {
                        let words = label(cell);
                        if index == 0 {
                            words.add_css_class("heading");
                        }
                        grid.attach(&words, column as i32, index as i32, 1, 1);
                    }
                }
                holder.append(&grid);
            }
        }
    }
}

pub fn window(object: &ObjectInfo) -> gtk::Window {
    let first = object.id.strip_prefix("tp:help/").unwrap_or("guide");
    let window = tp_ui::window(&tr("Help"), "org.tuxplace.help", "tp-help", 600, 440);
    let page = gtk::Box::new(gtk::Orientation::Vertical, 9);
    page.add_css_class("help-page");
    let scroller = gtk::ScrolledWindow::builder()
        .child(&page)
        .hexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    scroller.add_css_class("sunken");
    let list = gtk::ListBox::new();
    list.add_css_class("sunken");
    for (_, title) in PAGES {
        let words = gtk::Label::builder().label(tr(title)).xalign(0.0).build();
        tp_ui::add_row(&list, &words, &words.text());
    }
    let shown = scroller.clone();
    list.connect_row_selected(move |_, row| {
        let index = row.map_or(1, |row| row.index() as usize);
        if let Some((name, _)) = PAGES.get(index) {
            fill(&page, &read(name));
            shown.vadjustment().set_value(0.0);
        }
    });
    let index = PAGES
        .iter()
        .position(|(name, _)| *name == first)
        .unwrap_or(1);
    list.select_row(list.row_at_index(index as i32).as_ref());

    let turn = |label: &str, by: i32| {
        let button = gtk::Button::with_mnemonic(&tr(label));
        let list = list.clone();
        button.connect_clicked(move |_| {
            let now = list.selected_row().map_or(0, |row| row.index());
            if let Some(row) = list.row_at_index(now + by) {
                list.select_row(Some(&row));
            }
        });
        button
    };
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    bar.append(&turn("_Back", -1));
    bar.append(&turn("_Next", 1));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.set_vexpand(true);
    row.append(&list);
    row.append(&scroller);
    let all = gtk::Box::new(gtk::Orientation::Vertical, 6);
    for edge in ["top", "bottom", "start", "end"] {
        all.set_property(&format!("margin-{edge}"), 6);
    }
    all.append(&row);
    all.append(&bar);
    window.set_child(Some(&all));
    window
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_lines_together() {
        let parts = parse("# Hi\n\none\ntwo\n\n- a\n  b\n- c\n\n| x | y |\n|---|---|\n| 1 | 2 |\n");
        let cells = |a: &str, b: &str| vec![a.to_owned(), b.to_owned()];
        assert_eq!(
            parts,
            [
                Part::Heading("Hi".into(), true),
                Part::Text("one two".into()),
                Part::Item("a b".into()),
                Part::Item("c".into()),
                Part::Table(vec![cells("x", "y"), cells("1", "2")]),
            ]
        );
    }

    #[test]
    fn makes_links_and_bold_words() {
        assert_eq!(
            markup("a **b** & [c](tp:drives)."),
            "a <b>b</b> &amp; <a href=\"tp:drives\">c</a>."
        );
        for broken in ["**", "[", "[a](", "[a]", "a ** b"] {
            assert_eq!(markup(broken), broken);
        }
    }

    #[test]
    fn every_page_exists_and_its_markup_works() {
        for (name, _) in PAGES {
            let text = read(name);
            assert!(!text.starts_with("# Oops"), "{name} is missing");
            for part in parse(&text) {
                let words = match part {
                    Part::Heading(words, _) | Part::Text(words) | Part::Item(words) => words,
                    Part::Table(rows) => rows.concat().join(" "),
                };
                assert!(!markup(&words).contains("**"), "{name}: {words}");
            }
        }
    }
}
