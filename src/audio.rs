use crate::constants::Sound;
use std::collections::HashMap;
use std::io::Write as IoWrite;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Audio
// ---------------------------------------------------------------------------

const SR: u32 = 44100;
const SFX_DEBOUNCE: Duration = Duration::from_millis(100);

fn env_decay(i: usize, n: usize, power: f32) -> f32 {
    if n == 0 {
        return 0.0;
    }
    let t = (i as f32 / n as f32).clamp(0.0, 1.0);
    (1.0 - t).powf(power)
}

fn env_adsr(i: usize, n: usize, attack_frac: f32, decay_power: f32) -> f32 {
    if n == 0 {
        return 0.0;
    }
    let t = i as f32 / n as f32;
    let atk = attack_frac.clamp(0.001, 0.5);
    if t < atk {
        t / atk
    } else {
        let rem = (t - atk) / (1.0 - atk);
        (1.0 - rem.clamp(0.0, 1.0)).powf(decay_power)
    }
}

fn square_wave(freq: f32, dur: f32, amp: f32) -> Vec<f32> {
    let n = (dur * SR as f32) as usize;
    let mut out = vec![0.0; n];
    let mut phase = 0.0f32;
    let inc = freq / SR as f32;
    for i in 0..n {
        let e = env_decay(i, n, 2.0);
        let s = if phase < 0.5 { 1.0 } else { -1.0 };
        out[i] = s * amp * e;
        phase = (phase + inc).fract();
    }
    out
}

fn pulse_wave_freq_sweep(f_start: f32, f_end: f32, duty: f32, dur: f32, amp: f32, power: f32) -> Vec<f32> {
    let n = (dur * SR as f32).max(1.0) as usize;
    let mut out = vec![0.0; n];
    let mut phase = 0.0f32;
    for i in 0..n {
        let t = i as f32 / n as f32;
        let freq = f_start + (f_end - f_start) * t;
        phase = (phase + freq / SR as f32).fract();
        let s = if phase < duty { 1.0 } else { -1.0 };
        let e = env_adsr(i, n, 0.03, power);
        out[i] = s * amp * e;
    }
    out
}

fn triangle_wave_sweep(f_start: f32, f_end: f32, dur: f32, amp: f32, power: f32) -> Vec<f32> {
    let n = (dur * SR as f32).max(1.0) as usize;
    let mut out = vec![0.0; n];
    let mut phase = 0.0f32;
    for i in 0..n {
        let t = i as f32 / n as f32;
        let freq = f_start + (f_end - f_start) * t;
        phase = (phase + freq / SR as f32).fract();
        let s = 4.0 * (phase - 0.5).abs() - 1.0;
        let e = env_adsr(i, n, 0.02, power);
        out[i] = s * amp * e;
    }
    out
}

fn noise_burst_seeded(dur: f32, amp: f32, seed_init: u32, power: f32) -> Vec<f32> {
    let n = (dur * SR as f32).max(1.0) as usize;
    let mut out = vec![0.0; n];
    let mut seed: u32 = seed_init;
    let mut lp = 0.0f32;
    for i in 0..n {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let r = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
        // Light one-pole smoothing so noise has body rather than harsh aliasing
        lp = lp * 0.35 + r * 0.65;
        let e = env_decay(i, n, power);
        out[i] = lp * amp * e;
    }
    out
}

fn mix(a: &[f32], b: &[f32]) -> Vec<f32> {
    let n = a.len().max(b.len());
    let mut out = vec![0.0; n];
    for (i, v) in a.iter().enumerate() {
        out[i] += v;
    }
    for (i, v) in b.iter().enumerate() {
        out[i] += v;
    }
    for v in out.iter_mut() {
        *v = v.clamp(-0.95, 0.95);
    }
    out
}

fn midi_freq(n: u8) -> f32 {
    if n == 0 {
        return 0.0;
    }
    440.0 * 2.0f32.powf((n as f32 - 69.0) / 12.0)
}

#[derive(Clone, Copy)]
enum WaveKind {
    Pulse25,
    Pulse50,
    Triangle,
    Sawish,
}

fn render_melody_ext(
    notes: &[(u8, f32)],
    bpm: f32,
    wave_amp: f32,
    kind: WaveKind,
    lfo_rate_hz: f32,
    lfo_depth: f32,
) -> Vec<f32> {
    let spb = SR as f32 * 60.0 / bpm;
    let total_beats: f32 = notes.iter().map(|n| n.1).sum();
    let n = (total_beats * spb) as usize;
    let mut out = vec![0.0f32; n];
    let mut pos = 0.0f32;
    let mut phase = 0.0f32;

    for (note, beats) in notes {
        let freq = midi_freq(*note);
        let note_len = (beats * spb) as usize;
        let start = pos as usize;
        if freq > 0.0 && note_len > 0 {
            let gate = (note_len as f32 * 0.86).max(1.0);
            for j in 0..note_len {
                let i = start + j;
                if i >= out.len() {
                    break;
                }
                let t_global = i as f32 / SR as f32;
                let lfo = if lfo_rate_hz > 0.0 {
                    1.0 + lfo_depth * (2.0 * std::f32::consts::PI * lfo_rate_hz * t_global).sin()
                } else {
                    1.0
                };
                phase = (phase + (freq * lfo) / SR as f32).fract();

                let e = if (j as f32) < gate {
                    let t = j as f32 / gate;
                    (1.0 - 0.45 * t * t).max(0.0)
                } else {
                    let tail = (j as f32 - gate) / ((note_len as f32 - gate).max(1.0));
                    (0.55 * (1.0 - tail)).max(0.0)
                };

                let s = match kind {
                    WaveKind::Pulse25 => {
                        if phase < 0.25 {
                            1.0
                        } else {
                            -1.0
                        }
                    }
                    WaveKind::Pulse50 => {
                        if phase < 0.5 {
                            1.0
                        } else {
                            -1.0
                        }
                    }
                    WaveKind::Triangle => 4.0 * (phase - 0.5).abs() - 1.0,
                    WaveKind::Sawish => {
                        // Blended pulse + triangle for a classic demoscene bright lead
                        let sq = if phase < 0.5 { 0.65 } else { -0.65 };
                        let tri = 4.0 * (phase - 0.5).abs() - 1.0;
                        0.55 * sq + 0.45 * tri
                    }
                };
                out[i] = s * wave_amp * e;
            }
        } else {
            // Reset phase cleanly on rests/steps if desired
            phase = 0.0;
        }
        pos += note_len as f32;
    }
    out
}

fn build_demodrum_bed(total_samples: usize, bpm: f32, heavy_snare: bool) -> Vec<f32> {
    let spb = SR as f32 * 60.0 / bpm;
    let sixteenth = (0.25 * spb).max(1.0) as usize;
    let eighth = (0.5 * spb).max(1.0) as usize;
    let beat = spb.max(1.0) as usize;

    let kick_template = triangle_wave_sweep(145.0, 42.0, 0.09, 0.22, 3.0);
    let snare_noise = noise_burst_seeded(0.11, if heavy_snare { 0.14 } else { 0.09 }, 0x51A7, 2.6);
    let snare_body = triangle_wave_sweep(210.0, 95.0, 0.07, if heavy_snare { 0.10 } else { 0.06 }, 3.2);
    let closed_hat = noise_burst_seeded(0.028, 0.045, 0x9E37, 3.5);
    let open_hat = noise_burst_seeded(0.075, 0.04, 0x243F, 2.2);

    let mut drums = vec![0.0f32; total_samples];

    // Four-on-the-floor / driving kick on every beat
    let mut k_pos = 0usize;
    while k_pos < total_samples {
        for (j, &s) in kick_template.iter().enumerate() {
            if k_pos + j >= drums.len() {
                break;
            }
            drums[k_pos + j] += s;
        }
        k_pos += beat;
    }

    // Snare on beats 2 and 4 (1-indexed: beat 2 = +1*spb, beat 4 = +3*spb inside a 4-beat bar)
    let bar_samples = (4.0 * spb).max(1.0) as usize;
    let mut bar_pos = 0usize;
    while bar_pos < total_samples {
        for &offset_beats in &[1.0f32, 3.0f32] {
            let s_pos = bar_pos + (offset_beats * spb) as usize;
            for (j, &s) in snare_noise.iter().enumerate() {
                if s_pos + j >= drums.len() {
                    break;
                }
                drums[s_pos + j] += s;
            }
            for (j, &s) in snare_body.iter().enumerate() {
                if s_pos + j >= drums.len() {
                    break;
                }
                drums[s_pos + j] += s;
            }
        }
        bar_pos += bar_samples;
    }

    // 16th-note demoscene hi-hat groove with off-beat open accents
    let mut step = 0usize;
    let mut h_pos = 0usize;
    while h_pos < total_samples {
        let is_off_eighth = (step % 4) == 2;
        let hat_slice = if is_off_eighth { &open_hat } else { &closed_hat };
        let accent = if step % 2 == 0 { 1.0 } else { 0.72 };
        for (j, &s) in hat_slice.iter().enumerate() {
            if h_pos + j >= drums.len() {
                break;
            }
            drums[h_pos + j] += s * accent;
        }
        h_pos += sixteenth;
        step += 1;
    }

    let _ = eighth;
    drums
}

fn generate_music() -> Vec<f32> {
    // Upbeat demoscene tempo: 176 BPM
    // Target duration: ~300 seconds (5 minutes) -> 300 * 176 / 60 = 880 beats.
    let bpm = 176.0f32;
    let target_beats = 880.0f32;
    let spb = SR as f32 * 60.0 / bpm;
    let total_samples = (target_beats * spb) as usize;

    // 32-beat (8-bar) demoscene phrase A: Driving minor/major-lift tracker theme in A minor / C
    // MIDI: A3=57, C4=60, D4=62, E4=64, F4=65, G4=67, A4=69, B4=71, C5=72, D5=74, E5=76, G5=79
    let lead_phrase_1: &[(u8, f32)] = &[
        // Bar 1 (Am)
        (69, 0.5), (72, 0.5), (76, 0.5), (72, 0.5), (74, 0.5), (72, 0.5), (69, 0.5), (67, 0.5),
        // Bar 2 (F)
        (65, 0.5), (69, 0.5), (72, 0.5), (76, 0.5), (74, 0.5), (72, 0.5), (69, 1.0),
        // Bar 3 (C -> G)
        (72, 0.5), (76, 0.5), (79, 0.5), (76, 0.5), (74, 0.5), (72, 0.5), (71, 0.5), (67, 0.5),
        // Bar 4 (E7 turnaround)
        (69, 0.5), (71, 0.5), (72, 0.5), (74, 0.5), (76, 0.5), (74, 0.5), (71, 1.0),
        // Bar 5 (Am)
        (69, 0.5), (72, 0.5), (76, 0.5), (79, 0.5), (76, 0.5), (74, 0.5), (72, 0.5), (69, 0.5),
        // Bar 6 (Dm -> F)
        (74, 0.5), (76, 0.5), (77, 0.5), (76, 0.5), (74, 0.5), (72, 0.5), (69, 0.5), (72, 0.5),
        // Bar 7 (G -> Em)
        (71, 0.5), (74, 0.5), (76, 0.5), (74, 0.5), (71, 0.5), (67, 0.5), (64, 0.5), (67, 0.5),
        // Bar 8 (E7 -> Am tag)
        (68, 0.5), (71, 0.5), (74, 0.5), (71, 0.5), (69, 1.0), (0, 1.0),
    ];

    // 32-beat (8-bar) demoscene phrase B: High-energy arpeggiated / syncopated hook
    let lead_phrase_2: &[(u8, f32)] = &[
        // Bar 1
        (76, 0.25), (72, 0.25), (69, 0.5), (76, 0.25), (74, 0.25), (72, 0.5), (74, 0.5), (76, 0.5),
        // Bar 2
        (77, 0.5), (76, 0.25), (74, 0.25), (72, 0.5), (69, 0.5), (72, 0.5), (74, 0.5),
        // Bar 3
        (79, 0.5), (76, 0.5), (72, 0.5), (74, 0.5), (76, 0.5), (79, 0.5), (77, 0.5), (76, 0.5),
        // Bar 4
        (74, 0.5), (72, 0.5), (71, 0.5), (69, 0.5), (71, 1.0), (68, 1.0),
        // Bar 5
        (69, 0.25), (72, 0.25), (76, 0.25), (79, 0.25), (76, 0.5), (74, 0.5), (72, 0.5), (76, 0.5),
        // Bar 6
        (77, 0.5), (79, 0.5), (81, 0.5), (79, 0.5), (77, 0.5), (76, 0.5), (74, 0.5), (72, 0.5),
        // Bar 7
        (71, 0.5), (74, 0.5), (76, 0.5), (79, 0.5), (76, 0.5), (74, 0.5), (71, 0.5), (67, 0.5),
        // Bar 8
        (71, 0.5), (74, 0.5), (76, 0.5), (71, 0.5), (69, 1.5), (0, 0.5),
    ];

    // 32-beat (8-bar) demoscene phrase C: Bright synthwave/tracker lift into F - G - C - Am
    let lead_phrase_3: &[(u8, f32)] = &[
        // Bar 1 (F)
        (65, 0.5), (69, 0.5), (72, 0.5), (77, 0.5), (76, 0.5), (72, 0.5), (69, 1.0),
        // Bar 2 (G)
        (67, 0.5), (71, 0.5), (74, 0.5), (79, 0.5), (77, 0.5), (74, 0.5), (71, 1.0),
        // Bar 3 (C)
        (72, 0.5), (76, 0.5), (79, 0.5), (84, 0.5), (81, 0.5), (79, 0.5), (76, 1.0),
        // Bar 4 (Am -> E7)
        (72, 0.5), (74, 0.5), (76, 0.5), (74, 0.5), (71, 0.5), (68, 0.5), (71, 1.0),
        // Bar 5 (F)
        (69, 0.5), (72, 0.5), (76, 0.5), (77, 0.5), (79, 0.5), (77, 0.5), (76, 0.5), (72, 0.5),
        // Bar 6 (G)
        (71, 0.5), (74, 0.5), (76, 0.5), (79, 0.5), (81, 0.5), (79, 0.5), (76, 0.5), (74, 0.5),
        // Bar 7 (Dm -> E)
        (74, 0.5), (72, 0.5), (69, 0.5), (72, 0.5), (71, 0.5), (68, 0.5), (64, 0.5), (68, 0.5),
        // Bar 8 (E7 -> Am)
        (71, 0.5), (74, 0.5), (76, 0.5), (71, 0.5), (69, 2.0),
    ];

    // Fast 16th-note demoscene bassline (32 beats per block)
    let bass_block_am: &[(u8, f32)] = &[
        // Bar 1 (A2=45, E3=52, A3=57)
        (45, 0.25), (57, 0.25), (45, 0.25), (52, 0.25), (45, 0.25), (57, 0.25), (45, 0.25), (52, 0.25),
        (45, 0.25), (57, 0.25), (45, 0.25), (52, 0.25), (45, 0.25), (57, 0.25), (52, 0.25), (45, 0.25),
        // Bar 2 (F2=41, C3=48, F3=53)
        (41, 0.25), (53, 0.25), (41, 0.25), (48, 0.25), (41, 0.25), (53, 0.25), (41, 0.25), (48, 0.25),
        (41, 0.25), (53, 0.25), (41, 0.25), (48, 0.25), (41, 0.25), (53, 0.25), (48, 0.25), (41, 0.25),
        // Bar 3 (C3=48, G3=55, C4=60)
        (48, 0.25), (60, 0.25), (48, 0.25), (55, 0.25), (48, 0.25), (60, 0.25), (48, 0.25), (55, 0.25),
        (48, 0.25), (60, 0.25), (48, 0.25), (55, 0.25), (48, 0.25), (60, 0.25), (55, 0.25), (48, 0.25),
        // Bar 4 (E2=40, B2=47, E3=52)
        (40, 0.25), (52, 0.25), (40, 0.25), (47, 0.25), (40, 0.25), (52, 0.25), (40, 0.25), (47, 0.25),
        (40, 0.25), (52, 0.25), (40, 0.25), (47, 0.25), (40, 0.25), (52, 0.25), (47, 0.25), (44, 0.25),
        // Bar 5 (Am)
        (45, 0.25), (57, 0.25), (45, 0.25), (52, 0.25), (45, 0.25), (57, 0.25), (45, 0.25), (52, 0.25),
        (45, 0.25), (57, 0.25), (45, 0.25), (52, 0.25), (45, 0.25), (57, 0.25), (52, 0.25), (45, 0.25),
        // Bar 6 (Dm -> F)
        (50, 0.25), (62, 0.25), (50, 0.25), (57, 0.25), (50, 0.25), (62, 0.25), (50, 0.25), (57, 0.25),
        (41, 0.25), (53, 0.25), (41, 0.25), (48, 0.25), (41, 0.25), (53, 0.25), (48, 0.25), (41, 0.25),
        // Bar 7 (G -> Em)
        (43, 0.25), (55, 0.25), (43, 0.25), (50, 0.25), (43, 0.25), (55, 0.25), (43, 0.25), (50, 0.25),
        (40, 0.25), (52, 0.25), (40, 0.25), (47, 0.25), (40, 0.25), (52, 0.25), (47, 0.25), (40, 0.25),
        // Bar 8 (E7 -> Am)
        (40, 0.25), (52, 0.25), (40, 0.25), (47, 0.25), (40, 0.25), (52, 0.25), (47, 0.25), (40, 0.25),
        (45, 0.25), (57, 0.25), (45, 0.25), (52, 0.25), (45, 0.25), (57, 0.25), (52, 0.25), (45, 0.25),
    ];

    // Arp / chord shimmer layer (32 beats per block)
    let arp_block_am: &[(u8, f32)] = &[
        // Bar 1: A minor arp
        (69, 0.25), (72, 0.25), (76, 0.25), (72, 0.25), (69, 0.25), (72, 0.25), (76, 0.25), (72, 0.25),
        (69, 0.25), (72, 0.25), (76, 0.25), (72, 0.25), (69, 0.25), (72, 0.25), (76, 0.25), (72, 0.25),
        // Bar 2: F major arp
        (65, 0.25), (69, 0.25), (72, 0.25), (69, 0.25), (65, 0.25), (69, 0.25), (72, 0.25), (69, 0.25),
        (65, 0.25), (69, 0.25), (72, 0.25), (69, 0.25), (65, 0.25), (69, 0.25), (72, 0.25), (69, 0.25),
        // Bar 3: C major arp
        (67, 0.25), (72, 0.25), (76, 0.25), (72, 0.25), (67, 0.25), (72, 0.25), (76, 0.25), (72, 0.25),
        (67, 0.25), (72, 0.25), (76, 0.25), (72, 0.25), (67, 0.25), (72, 0.25), (76, 0.25), (72, 0.25),
        // Bar 4: E major / E7 arp
        (64, 0.25), (68, 0.25), (71, 0.25), (68, 0.25), (64, 0.25), (68, 0.25), (71, 0.25), (68, 0.25),
        (64, 0.25), (68, 0.25), (71, 0.25), (74, 0.25), (71, 0.25), (68, 0.25), (64, 0.25), (68, 0.25),
        // Bar 5-8: Repeat 32-beat arp cycle
        (69, 0.25), (72, 0.25), (76, 0.25), (72, 0.25), (69, 0.25), (72, 0.25), (76, 0.25), (72, 0.25),
        (69, 0.25), (72, 0.25), (76, 0.25), (72, 0.25), (69, 0.25), (72, 0.25), (76, 0.25), (72, 0.25),
        (65, 0.25), (69, 0.25), (72, 0.25), (69, 0.25), (65, 0.25), (69, 0.25), (72, 0.25), (69, 0.25),
        (65, 0.25), (69, 0.25), (72, 0.25), (69, 0.25), (65, 0.25), (69, 0.25), (72, 0.25), (69, 0.25),
        (67, 0.25), (72, 0.25), (76, 0.25), (72, 0.25), (67, 0.25), (72, 0.25), (76, 0.25), (72, 0.25),
        (67, 0.25), (72, 0.25), (76, 0.25), (72, 0.25), (67, 0.25), (72, 0.25), (76, 0.25), (72, 0.25),
        (64, 0.25), (68, 0.25), (71, 0.25), (68, 0.25), (64, 0.25), (68, 0.25), (71, 0.25), (68, 0.25),
        (64, 0.25), (68, 0.25), (71, 0.25), (74, 0.25), (71, 0.25), (68, 0.25), (64, 0.25), (68, 0.25),
    ];

    // Build an ~880-beat (5-minute @ 176 BPM) demoscene arrangement (27 x 32-beat blocks = 864 beats, plus 16-beat outro/loop tail = 880 beats)
    let arrangement_leads: [&[(u8, f32)]; 27] = [
        // Intro build (blocks 0..3)
        lead_phrase_1, lead_phrase_1, lead_phrase_2, lead_phrase_2,
        // Main theme + lift (blocks 4..11)
        lead_phrase_1, lead_phrase_2, lead_phrase_3, lead_phrase_2,
        lead_phrase_1, lead_phrase_3, lead_phrase_2, lead_phrase_3,
        // Mid-track demoscene showcase (blocks 12..19)
        lead_phrase_2, lead_phrase_2, lead_phrase_3, lead_phrase_1,
        lead_phrase_2, lead_phrase_3, lead_phrase_1, lead_phrase_2,
        // Final high-energy run (blocks 20..26)
        lead_phrase_3, lead_phrase_2, lead_phrase_3, lead_phrase_2,
        lead_phrase_1, lead_phrase_3, lead_phrase_2,
    ];

    let mut lead_notes = Vec::new();
    let mut bass_notes = Vec::new();
    let mut arp_notes = Vec::new();

    for (idx, phrase) in arrangement_leads.iter().enumerate() {
        lead_notes.extend_from_slice(phrase);
        bass_notes.extend_from_slice(bass_block_am);
        // Bring in the rapid arpeggio layer after the first two intro blocks and every other high-energy block
        if idx >= 2 && (idx % 3 != 1) {
            arp_notes.extend_from_slice(arp_block_am);
        } else {
            arp_notes.push((0, 32.0));
        }
    }

    // Add 16 beats so total beats = 880 (~5 minutes at 176 BPM)
    lead_notes.extend_from_slice(&lead_phrase_1[..16]);
    bass_notes.extend_from_slice(&bass_block_am[..32]);
    arp_notes.extend_from_slice(&arp_block_am[..32]);

    let mut lead = render_melody_ext(&lead_notes, bpm, 0.115, WaveKind::Sawish, 5.5, 0.008);
    let mut bass = render_melody_ext(&bass_notes, bpm, 0.145, WaveKind::Triangle, 0.0, 0.0);
    let mut arp = render_melody_ext(&arp_notes, bpm, 0.055, WaveKind::Pulse25, 3.0, 0.004);
    let mut drums = build_demodrum_bed(total_samples, bpm, true);

    lead.resize(total_samples, 0.0);
    bass.resize(total_samples, 0.0);
    arp.resize(total_samples, 0.0);
    drums.resize(total_samples, 0.0);

    // Smooth fade-in (1.5s) and fade-out (3.0s) so the 5-minute track sounds polished
    let fade_in = (1.5 * SR as f32) as usize;
    let fade_out = (3.0 * SR as f32) as usize;
    for i in 0..total_samples {
        let mut gain = 1.0f32;
        if i < fade_in {
            gain *= i as f32 / fade_in.max(1) as f32;
        }
        if i + fade_out > total_samples {
            let rem = (total_samples - i) as f32 / fade_out.max(1) as f32;
            gain *= rem.clamp(0.0, 1.0);
        }
        lead[i] *= gain;
        bass[i] *= gain;
        arp[i] *= gain;
        drums[i] *= gain;
    }

    let m1 = mix(&lead, &bass);
    let m2 = mix(&m1, &arp);
    mix(&m2, &drums)
}

// ---------------------------------------------------------------------------
// Elaborate Demoscene / Arcade SFX
// ---------------------------------------------------------------------------

fn bomb_sfx() -> Vec<f32> {
    // Quick fuse-drop sweep + crisp pulse ping
    let sweep = pulse_wave_freq_sweep(560.0, 140.0, 0.25, 0.14, 0.24, 2.4);
    let ping = pulse_wave_freq_sweep(880.0, 660.0, 0.5, 0.05, 0.12, 3.0);
    mix(&sweep, &ping)
}

fn explosion_sfx() -> Vec<f32> {
    // Layered blast: sub drop + wide noise roar + gritty mid-low crunch
    let sub = triangle_wave_sweep(130.0, 32.0, 0.55, 0.34, 2.2);
    let roar = noise_burst_seeded(0.55, 0.42, 0xBAD5EED, 1.8);
    let crunch = pulse_wave_freq_sweep(190.0, 48.0, 0.25, 0.35, 0.22, 2.8);
    let ab = mix(&sub, &roar);
    mix(&ab, &crunch)
}

fn powerup_sfx() -> Vec<f32> {
    // Fast rising demoscene arpeggio with octave sparkle
    let steps: &[(f32, f32, f32)] = &[
        (523.25, 0.055, 0.22), // C5
        (659.25, 0.055, 0.23), // E5
        (783.99, 0.055, 0.24), // G5
        (1046.50, 0.065, 0.25), // C6
        (1318.51, 0.12, 0.24), // E6 shimmer
    ];
    let mut out = Vec::new();
    for &(f, d, a) in steps {
        let main = pulse_wave_freq_sweep(f, f * 1.03, 0.25, d, a, 2.2);
        let oct = triangle_wave_sweep(f * 2.0, f * 2.04, d * 0.85, a * 0.35, 3.0);
        out.extend(mix(&main, &oct));
    }
    out
}

fn level_up_sfx() -> Vec<f32> {
    // Upbeat fanfare progression with punchy chord feel
    let notes: &[(f32, f32)] = &[
        (523.25, 0.09), // C5
        (659.25, 0.09), // E5
        (783.99, 0.09), // G5
        (1046.50, 0.14), // C6
        (783.99, 0.08), // G5
        (1046.50, 0.24), // C6 hold
    ];
    let mut out = Vec::new();
    for &(f, d) in notes {
        let lead = pulse_wave_freq_sweep(f, f, 0.5, d, 0.24, 1.8);
        let fifth = triangle_wave_sweep(f * 1.5, f * 1.5, d, 0.12, 2.0);
        out.extend(mix(&lead, &fifth));
    }
    out
}

fn death_sfx() -> Vec<f32> {
    // Dramatic descending pitch-drop + noise tail
    let drop = pulse_wave_freq_sweep(440.0, 68.0, 0.25, 0.52, 0.26, 1.7);
    let sub = triangle_wave_sweep(220.0, 40.0, 0.52, 0.22, 1.9);
    let static_tail = noise_burst_seeded(0.35, 0.16, 0xDEAD0001, 2.2);
    let ab = mix(&drop, &sub);
    mix(&ab, &static_tail)
}

fn kill_sfx() -> Vec<f32> {
    // Snappy two-stage hit confirm
    let hit1 = pulse_wave_freq_sweep(740.0, 1180.0, 0.25, 0.045, 0.22, 2.5);
    let hit2 = triangle_wave_sweep(1480.0, 980.0, 0.075, 0.18, 3.0);
    [hit1, hit2].concat()
}

fn sfx_buffer(sound: Sound) -> Vec<f32> {
    match sound {
        Sound::Bomb => bomb_sfx(),
        Sound::Explosion => explosion_sfx(),
        Sound::Powerup => powerup_sfx(),
        Sound::LevelUp => level_up_sfx(),
        Sound::Death => death_sfx(),
        Sound::Kill => kill_sfx(),
    }
}

fn write_wav(path: &str, samples: &[f32]) {
    let mut file = std::fs::File::create(path).unwrap();
    let data_len = (samples.len() * 2) as u32;
    let file_len = 36 + data_len;
    file.write_all(b"RIFF").unwrap();
    file.write_all(&file_len.to_le_bytes()).unwrap();
    file.write_all(b"WAVE").unwrap();
    file.write_all(b"fmt ").unwrap();
    file.write_all(&16u32.to_le_bytes()).unwrap();
    file.write_all(&1u16.to_le_bytes()).unwrap();
    file.write_all(&1u16.to_le_bytes()).unwrap();
    file.write_all(&SR.to_le_bytes()).unwrap();
    let byte_rate = SR * 2;
    file.write_all(&byte_rate.to_le_bytes()).unwrap();
    file.write_all(&2u16.to_le_bytes()).unwrap();
    file.write_all(&16u16.to_le_bytes()).unwrap();
    file.write_all(b"data").unwrap();
    file.write_all(&data_len.to_le_bytes()).unwrap();
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        file.write_all(&v.to_le_bytes()).unwrap();
    }
}

fn player_cmd() -> &'static str {
    if std::path::Path::new("/usr/bin/afplay").exists() {
        "afplay"
    } else if std::path::Path::new("/usr/bin/aplay").exists() {
        "aplay"
    } else {
        ""
    }
}

pub struct Audio {
    pub(crate) sfx: HashMap<Sound, String>,
    pub(crate) last_sfx_play: Mutex<HashMap<Sound, Instant>>,
    pub(crate) stop: Arc<AtomicBool>,
    pub(crate) muted: Arc<AtomicBool>,
    pub(crate) music_thread: Option<std::thread::JoinHandle<()>>,
}

impl Audio {
    pub fn new(no_music: bool) -> Option<Self> {
        let cmd = player_cmd();
        if cmd.is_empty() {
            return None;
        }

        let base = user_data_dir()?;
        let dir = base.join("audio");
        let _ = std::fs::create_dir_all(&dir);

        let mut sfx = HashMap::new();
        for s in [
            Sound::Bomb,
            Sound::Explosion,
            Sound::Powerup,
            Sound::LevelUp,
            Sound::Death,
            Sound::Kill,
        ] {
            let path_buf = dir.join(format!("{:?}.wav", s));
            let path = path_buf.to_string_lossy().to_string();
            if !path_buf.exists() {
                write_wav(&path, &sfx_buffer(s));
            }
            sfx.insert(s, path);
        }

        let music_path_buf = dir.join("music.wav");
        let music_path = music_path_buf.to_string_lossy().to_string();
        if !no_music && !music_path_buf.exists() {
            println!("Waking up the DJ...");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            write_wav(&music_path, &generate_music());
        }

        let stop = Arc::new(AtomicBool::new(false));
        let muted = Arc::new(AtomicBool::new(false));
        let music_thread = if no_music {
            None
        } else {
            let stop_clone = stop.clone();
            let muted_clone = muted.clone();
            let music_path_clone = music_path.clone();
            let cmd_str = cmd.to_string();
            Some(std::thread::spawn(move || {
            while !stop_clone.load(Ordering::Relaxed) {
                if muted_clone.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                let mut child = match Command::new(&cmd_str).arg(&music_path_clone).spawn() {
                    Ok(c) => c,
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(100));
                        continue;
                    }
                };
                while !stop_clone.load(Ordering::Relaxed) {
                    if muted_clone.load(Ordering::Relaxed) {
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                    match child.try_wait() {
                        Ok(Some(_)) => break,
                        Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                        Err(_) => break,
                    }
                }
                if stop_clone.load(Ordering::Relaxed) {
                    let _ = child.kill();
                }
                let _ = child.wait();
            }
        }))
        };

        Some(Audio {
            sfx,
            last_sfx_play: Mutex::new(HashMap::new()),
            stop,
            muted,
            music_thread: music_thread,
        })
    }

    pub fn play(&self, sound: Sound) {
        if self.muted.load(Ordering::Relaxed) {
            return;
        }
        let cmd = player_cmd();
        if cmd.is_empty() {
            return;
        }

        let now = Instant::now();
        {
            let mut guard = self.last_sfx_play.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(&prev) = guard.get(&sound) {
                if now.duration_since(prev) < SFX_DEBOUNCE {
                    return;
                }
            }
            guard.insert(sound, now);
        }

        if let Some(path) = self.sfx.get(&sound) {
            let path = path.clone();
            let cmd = cmd.to_string();
            std::thread::spawn(move || {
                let _ = Command::new(&cmd).arg(&path).output();
            });
        }
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.music_thread.take() {
            let _ = t.join();
        }
        let _ = ();
    }
}

pub fn user_data_dir() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    let dir = std::path::PathBuf::from(home).join(".bomberbot");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}