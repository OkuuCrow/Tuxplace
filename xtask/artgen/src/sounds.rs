//! Every sound, made from plain math. They're mono WAV files at 22 kHz, because that's
//! what an old sound card would've played.

use std::f32::consts::TAU;
use std::fs;
use std::path::Path;

use crate::Done;

const RATE: u32 = 22_050;

struct Note {
    /// When it starts and how long it rings, in seconds.
    start: f32,
    length: f32,
    pitch: f32,
    loud: f32,
    voice: Voice,
}

#[derive(Clone, Copy)]
enum Voice {
    /// A bell: it starts bright and gets softer.
    Bell,
    /// A buzzy old computer tone.
    Square,
    /// Hiss, for the shredder. The pitch says how often it stutters.
    Noise,
    /// A tone that slides up or down. The number says how far.
    Slide(f32),
}

fn note(start: f32, length: f32, pitch: f32, loud: f32, voice: Voice) -> Note {
    Note {
        start,
        length,
        pitch,
        loud,
        voice,
    }
}

fn mix(notes: &[Note]) -> Vec<i16> {
    let end = notes
        .iter()
        .map(|note| note.start + note.length)
        .fold(0.0, f32::max);
    let mut out = vec![0.0_f32; (end * RATE as f32) as usize + 1];
    // This makes the same "random" numbers every time, so the files never change.
    let mut seed = 0x02f6_e2b1_u32;
    for note in notes {
        let first = (note.start * RATE as f32) as usize;
        for step in 0..(note.length * RATE as f32) as usize {
            let time = step as f32 / RATE as f32;
            let done = time / note.length;
            let turn = time * note.pitch * TAU;
            // A quick fade in and out, or the speaker would click.
            let edge = (time * 200.0).min(1.0) * ((1.0 - done) * 20.0).min(1.0);
            let value = match note.voice {
                Voice::Bell => {
                    let fade = (-4.0 * done).exp();
                    (turn.sin()
                        + 0.4 * (turn * 2.0).sin() * fade
                        + 0.2 * (turn * 3.01).sin() * fade)
                        * fade
                }
                Voice::Square => turn.sin().signum() * 0.4 * (1.0 - done * 0.5),
                Voice::Noise => {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    let hiss = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
                    hiss * (0.55 + 0.45 * turn.sin().signum()) * 0.6
                }
                Voice::Slide(amount) => {
                    (TAU * (note.pitch * time + amount * time * done / 2.0)).sin()
                        * (1.0 - done * 0.4)
                }
            };
            if let Some(slot) = out.get_mut(first + step) {
                *slot += value * edge * note.loud;
            }
        }
    }
    out.iter()
        .map(|value| (value.clamp(-1.0, 1.0) * 30_000.0) as i16)
        .collect()
}

pub fn write(dir: &Path) -> Done {
    use Voice::{Bell, Noise, Slide, Square};
    fs::create_dir_all(dir)?;
    let sounds: [(&str, Vec<Note>); 12] = [
        (
            "startup",
            vec![
                note(0.0, 1.3, 261.6, 0.3, Bell),
                note(0.12, 1.3, 392.0, 0.3, Bell),
                note(0.24, 1.3, 523.3, 0.3, Bell),
                note(0.42, 1.6, 659.3, 0.35, Bell),
            ],
        ),
        (
            "shutdown",
            vec![
                note(0.0, 0.9, 523.3, 0.3, Bell),
                note(0.15, 0.9, 392.0, 0.3, Bell),
                note(0.3, 1.2, 261.6, 0.35, Bell),
            ],
        ),
        (
            "error",
            vec![
                note(0.0, 0.16, 196.0, 0.5, Square),
                note(0.2, 0.28, 147.0, 0.5, Square),
            ],
        ),
        (
            "warning",
            vec![
                note(0.0, 0.5, 440.0, 0.5, Bell),
                note(0.16, 0.5, 349.2, 0.5, Bell),
            ],
        ),
        ("information", vec![note(0.0, 0.6, 784.0, 0.45, Bell)]),
        (
            "question",
            vec![
                note(0.0, 0.4, 523.3, 0.4, Bell),
                note(0.13, 0.6, 698.5, 0.45, Bell),
            ],
        ),
        (
            "notification",
            vec![
                note(0.0, 0.4, 880.0, 0.35, Bell),
                note(0.1, 0.5, 1174.7, 0.35, Bell),
            ],
        ),
        (
            "shred",
            vec![
                note(0.0, 0.6, 32.0, 0.45, Noise),
                note(0.0, 0.6, 90.0, 0.2, Square),
            ],
        ),
        (
            "empty-shredder",
            vec![
                note(0.0, 0.35, 14.0, 0.4, Noise),
                note(0.3, 0.25, 120.0, 0.6, Slide(-60.0)),
            ],
        ),
        (
            "window-open",
            vec![note(0.0, 0.12, 320.0, 0.4, Slide(420.0))],
        ),
        (
            "window-close",
            vec![note(0.0, 0.12, 740.0, 0.4, Slide(-420.0))],
        ),
        (
            "lock",
            vec![
                note(0.0, 0.05, 900.0, 0.6, Square),
                note(0.09, 0.09, 420.0, 0.6, Square),
            ],
        ),
    ];
    for (name, notes) in &sounds {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut file = hound::WavWriter::create(dir.join(format!("{name}.wav")), spec)?;
        for sample in mix(notes) {
            file.write_sample(sample)?;
        }
        file.finalize()?;
    }
    println!("{} sounds", sounds.len());
    Ok(())
}
