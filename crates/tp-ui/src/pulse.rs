//! A chart of how busy the computer is: the processor in green, memory in yellow.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{cairo, glib};
use tp_common::i18n::tr;

#[derive(Default)]
struct Load {
    points: usize,
    /// Busy and total time since the computer started.
    last: (u64, u64),
    processor: VecDeque<f64>,
    memory: VecDeque<f64>,
}

fn processor_times() -> Option<(u64, u64)> {
    let text = fs::read_to_string("/proc/stat").ok()?;
    let numbers: Vec<u64> = text
        .lines()
        .next()?
        .split_whitespace()
        .skip(1)
        .filter_map(|word| word.parse().ok())
        .collect();
    let total = numbers.iter().sum();
    // Waiting for a disk isn't work.
    let idle = numbers.get(3)? + numbers.get(4)?;
    Some((total - idle, total))
}

fn memory_used() -> Option<f64> {
    let text = fs::read_to_string("/proc/meminfo").ok()?;
    let read = |name: &str| -> Option<f64> {
        text.lines()
            .find_map(|line| line.strip_prefix(name))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    };
    Some(1.0 - read("MemAvailable:")? / read("MemTotal:")?)
}

impl Load {
    fn new(points: usize) -> Self {
        Self {
            points,
            last: processor_times().unwrap_or_default(),
            ..Self::default()
        }
    }

    fn measure(&mut self) {
        let now = processor_times().unwrap_or(self.last);
        let (busy, total) = (
            now.0.saturating_sub(self.last.0),
            now.1.saturating_sub(self.last.1),
        );
        self.last = now;
        let points = self.points;
        let push = |list: &mut VecDeque<f64>, value: f64| {
            list.push_back(value);
            if list.len() > points {
                list.pop_front();
            }
        };
        push(
            &mut self.processor,
            if total == 0 {
                0.0
            } else {
                busy as f64 / total as f64
            },
        );
        push(&mut self.memory, memory_used().unwrap_or(0.0));
    }
}

fn line(context: &cairo::Context, values: &VecDeque<f64>, points: usize, size: (f64, f64)) {
    let start = points - values.len();
    for (index, value) in values.iter().enumerate() {
        let x = (start + index) as f64 * size.0 / (points - 1) as f64;
        context.line_to(x, size.1 - 1.0 - value * (size.1 - 2.0));
    }
    // Drawing onto a widget can't fail in a way that anyone could fix.
    let _ = context.stroke();
}

/// Makes a chart that updates every two seconds and remembers this many points.
pub fn chart(width: i32, height: i32, points: usize) -> gtk4::DrawingArea {
    let area = gtk4::DrawingArea::builder()
        .content_width(width)
        .content_height(height)
        .build();
    let load = Rc::new(RefCell::new(Load::new(points)));
    let shown = load.clone();
    area.set_draw_func(move |_, context, width, height| {
        let size = (f64::from(width), f64::from(height));
        context.set_source_rgb(0.0, 0.0, 0.0);
        let _ = context.paint();
        // The small one on the panel has no room for a grid.
        if size.1 > 60.0 {
            context.set_source_rgb(0.0, 0.3, 0.1);
            context.set_line_width(1.0);
            for part in 1..4 {
                let y = (size.1 * f64::from(part) / 4.0).round() + 0.5;
                context.move_to(0.0, y);
                context.line_to(size.0, y);
            }
            let _ = context.stroke();
        }
        let load = shown.borrow();
        context.set_line_width(if size.1 > 60.0 { 2.0 } else { 1.0 });
        context.set_source_rgb(0.9, 0.8, 0.2);
        line(context, &load.memory, points, size);
        context.set_source_rgb(0.2, 0.9, 0.3);
        line(context, &load.processor, points, size);
    });
    let weak = area.downgrade();
    glib::timeout_add_seconds_local(2, move || {
        let Some(area) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let mut load = load.borrow_mut();
        load.measure();
        let percent = |list: &VecDeque<f64>| format!("{:.0}%", list.back().unwrap_or(&0.0) * 100.0);
        let tip = tr("Processor %1, memory %2")
            .replace("%1", &percent(&load.processor))
            .replace("%2", &percent(&load.memory));
        area.set_tooltip_text(Some(&tip));
        area.queue_draw();
        glib::ControlFlow::Continue
    });
    area
}

#[cfg(test)]
mod tests {
    use super::Load;

    #[test]
    fn measures_this_computer() {
        let mut load = Load::new(30);
        for _ in 0..35 {
            load.measure();
        }
        assert_eq!(load.processor.len(), 30);
        assert!(load.memory.iter().all(|value| (0.0..=1.0).contains(value)));
    }
}
