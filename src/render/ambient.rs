//! Procedural forest ambience (birds, wind bed) — no external assets.
//!
//! A dim, seamlessly-looping stereo WAV is synthesized at startup: a softly
//! modulated filtered-noise bed (leaves / distant wind) with occasional
//! birdsong chirps laid on top. The loop is made seamless by fading the
//! bed out and back in across a short span at the seam, and by keeping the
//! birdsong well away from that span (so no chirp is cut at the wrap).

use bevy::audio::{AudioPlayer, AudioSource, PlaybackSettings, Volume};
use bevy::prelude::*;
use rand::rngs::SmallRng;
use rand::{RngExt, SeedableRng};
use std::sync::Arc;

const SAMPLE_RATE: u32 = 32000;
const DURATION_S: f32 = 18.0;
/// Dead silence around the loop seam (one short fade at the head, one at the tail).
const SEAM_FADE_S: f32 = 0.5;

/// Deterministic pseudo-noise so the ambience is identical across runs.
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn generate_samples() -> Vec<(f32, f32)> {
    let n = (SAMPLE_RATE as f32 * DURATION_S) as usize;
    let mut left = vec![0.0f32; n];
    let mut right = vec![0.0f32; n];

    let mut rng = SmallRng::seed_from_u64(0x1AF3_0001);

    // ---- wind bed: lowpassed white noise with a slow amplitude LFO ----
    let mut lp = 0.0f32;
    let lp_alpha = 0.012f32;
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE as f32;
        let white = rng.random::<f32>() * 2.0 - 1.0;
        lp += lp_alpha * (white - lp);
        let lfo = 0.5 + 0.5 * (t * 0.23 * std::f32::consts::TAU).sin();
        let lfo_slow = 0.5 + 0.5 * (t * 0.041 * std::f32::consts::TAU).sin();
        let bed = lp * (0.50 + 0.50 * lfo) * (0.60 + 0.40 * lfo_slow);
        left[i] = bed * 0.40;
        right[i] = bed * 0.40;
    }

    // ---- birdsong: a handful of chirps spread across the loop interior ----
    let chirps = 9;
    for _ in 0..chirps {
        let start = 1.4 + rng.random::<f32>() * (DURATION_S - 2.8);
        let blips = 2 + (rng.random::<f32>() * 3.0) as usize;
        let pan = rng.random::<f32>() * 2.0 - 1.0;
        let f0 = 2300.0 + rng.random::<f32>() * 1900.0;
        let sweep_up = rng.random::<f32>() < 0.6;
        let gain_l = (1.0 - pan / 2.0).sqrt();
        let gain_r = (1.0 + pan / 2.0).sqrt();
        let mut t = start;
        for _ in 0..blips {
            let dur = 0.045 + rng.random::<f32>() * 0.075;
            let f_end = if sweep_up { f0 * 1.4 } else { f0 * 0.72 };
            let amp = 0.13 + rng.random::<f32>() * 0.10;
            let s0 = (t * SAMPLE_RATE as f32) as usize;
            let s1 = (((t + dur) * SAMPLE_RATE as f32) as usize).min(n);
            let mut ph = 0.0f32;
            for i in s0..s1 {
                let tt = (i as f32 - t * SAMPLE_RATE as f32) / SAMPLE_RATE as f32;
                let frac = (tt / dur).clamp(0.0, 1.0);
                let sweep = f0 + (f_end - f0) * frac;
                ph += sweep * std::f32::consts::TAU / SAMPLE_RATE as f32;
                // smooth raised-cosine-ish envelope
                let env = (std::f32::consts::PI * frac).sin().max(0.0);
                let env = env * env;
                let s = env * amp * ph.sin();
                left[i] += s * gain_l;
                right[i] += s * gain_r;
            }
            t += dur + 0.03 + rng.random::<f32>() * 0.10;
        }
    }

    // ---- seam-safe fade: silence around the wrap point ----
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE as f32;
        let head = smoothstep(0.0, SEAM_FADE_S, t);
        let tail = smoothstep(0.0, SEAM_FADE_S, DURATION_S - t);
        let f = head.min(tail);
        left[i] *= f;
        right[i] *= f;
    }

    (0..n).map(|i| (left[i], right[i])).collect()
}

fn wav_bytes(samples: &[(f32, f32)]) -> Vec<u8> {
    let n = samples.len();
    let num_channels = 2u16;
    let bits_per_sample = 16u16;
    let block_align = num_channels * (bits_per_sample / 8);
    let data_len = (n * block_align as usize) as u32;
    let byte_rate = SAMPLE_RATE * u32::from(block_align);

    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36u32 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&num_channels.to_le_bytes());
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for &(l, r) in samples {
        let l = (l.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        let r = (r.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&l.to_le_bytes());
        out.extend_from_slice(&r.to_le_bytes());
    }
    out
}

/// Startup system: synthesize the WAV and spawn it as a looping dim loop.
pub fn spawn_ambient(mut commands: Commands, mut sources: ResMut<Assets<AudioSource>>) {
    let samples = generate_samples();
    let wav = wav_bytes(&samples);
    let handle = sources.add(AudioSource {
        bytes: Arc::from(wav.as_slice()),
    });
    commands.spawn((
        AudioPlayer::new(handle),
        PlaybackSettings::LOOP.with_volume(Volume::Linear(0.32)),
    ));
}
