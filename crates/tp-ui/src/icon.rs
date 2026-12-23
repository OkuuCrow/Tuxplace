//! Pictures for objects.

use gtk4::prelude::*;

/// Shows an icon by its name in the icon theme, or by its path.
pub fn image(name: &str, size: i32) -> gtk4::Image {
    let image = gtk4::Image::new();
    set(&image, name, size);
    image
}

pub fn set(image: &gtk4::Image, name: &str, size: i32) {
    image.set_pixel_size(size);
    if name.starts_with('/') {
        image.set_from_file(Some(name));
        return;
    }
    let known = gtk4::IconTheme::for_display(&image.display()).has_icon(name);
    image.set_icon_name(Some(if known { name } else { "application-x-generic" }));
}

/// A flat button with just a small picture on it, and a yellow tip that says what it does.
pub fn button(name: &str, tip: &str, size: i32) -> gtk4::Button {
    let button = gtk4::Button::new();
    button.set_child(Some(&image(name, size)));
    button.add_css_class("flat");
    button.set_tooltip_text(Some(tip));
    button.update_property(&[gtk4::accessible::Property::Label(tip)]);
    button
}
