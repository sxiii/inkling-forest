//! Procedural forest ambience (birds, wind bed) — no external assets.
//!
//! A dim, seamlessly-looping stereo WAV is synthesized at startup: a softly
//! modulated filtered-noise bed (leaves / distant wind) with occasional
//! birdsong chirps laid on top. The loop is made seamless by fading the
//! bed out and back in across a short span at the seam, and by keeping the
//! birdsong well away from that span (so no chirp is cut at the wrap).

use bevy::audio::{
    AudioPlayer, AudioSink, AudioSinkPlayback, AudioSource, PlaybackSettings, Volume,
};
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

    // ---- quiet instrumental pad: Am - F - C - G ----
    let chords = [
        [220.00, 261.63, 329.63],
        [174.61, 220.00, 261.63],
        [261.63, 329.63, 392.00],
        [196.00, 246.94, 293.66],
    ];
    let chord_len = DURATION_S / chords.len() as f32;
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE as f32;
        let section = (t / chord_len).floor() as usize % chords.len();
        let next = (section + 1) % chords.len();
        let within = t % chord_len;
        let blend = smoothstep(chord_len - 0.8, chord_len, within);
        let mut pad = 0.0;
        for (&from, &to) in chords[section].iter().zip(&chords[next]) {
            let f = from * (1.0 - blend) + to * blend;
            let phase = t * f * std::f32::consts::TAU;
            let slow = 0.88 + 0.12 * (t * 0.11 * std::f32::consts::TAU).sin();
            pad += (phase.sin() + 0.25 * (phase * 2.0).sin()) * slow;
        }
        left[i] += pad * 0.025;
        right[i] += pad * 0.023;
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

fn generate_music(track: usize) -> Vec<(f32, f32)> {
    let roots = [110.0f32, 87.31, 130.81, 98.0];
    let scale = [1.0f32, 1.5, 1.78, 2.0, 2.67, 3.0, 4.0, 5.34];
    let n = (SAMPLE_RATE as f32 * DURATION_S) as usize;
    let mut samples = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE as f32;
        let beat = t * (if track == 0 { 92.0 } else { 76.0 }) / 60.0;
        let bar = beat as usize / 4;
        let step = (beat * 2.0) as usize % 8;
        let root = roots[bar % roots.len()];
        let mut sample = 0.0;
        match track {
            0 => {
                let phase = t * root * scale[(step + bar * 3) % scale.len()];
                let attack = (beat.fract() / 0.08).clamp(0.0, 1.0);
                let release = (1.0 - beat.fract()).clamp(0.0, 1.0);
                let envelope = attack.min((release / 0.25).clamp(0.0, 1.0));
                let phase = phase * std::f32::consts::TAU;
                let pluck = phase.sin() + 0.34 * (phase * 2.0).sin() + 0.12 * (phase * 3.0).sin();
                let bass = (t * root * 0.5 * std::f32::consts::TAU).sin() * 0.28;
                sample = (pluck * envelope + bass) * 0.12;
            }
            1 => {
                let chord = [root, root * 1.25, root * 1.5, root * 2.0];
                let swell = 0.72 + 0.28 * (t * 0.09 * std::f32::consts::TAU).sin();
                for (voice, frequency) in chord.into_iter().enumerate() {
                    let detune = 1.0 + voice as f32 * 0.0015;
                    sample += (t * frequency * detune * std::f32::consts::TAU).sin() * swell;
                }
                sample *= 0.055;
            }
            _ => {
                let note = root * scale[(step * 3 + bar) % scale.len()] * 0.5;
                let phase = t * note * std::f32::consts::TAU;
                let envelope = (1.0 - beat.fract()).powi(3);
                let bass = (t * root * 0.5 * std::f32::consts::TAU).sin();
                sample = (phase.sin() * envelope + bass * 0.35) * 0.14;
            }
        }
        let fade_in = smoothstep(0.0, SEAM_FADE_S, t);
        let fade_out = smoothstep(0.0, SEAM_FADE_S, DURATION_S - t);
        let pan = 0.94 + 0.06 * (t * 0.07 * std::f32::consts::TAU).sin();
        let audible = sample * fade_in.min(fade_out);
        samples.push((audible, audible * pan));
    }
    samples
}

#[derive(Resource)]
pub struct MusicTracks {
    entities: Vec<Entity>,
    selected: usize,
}

/// Startup system: synthesize the ambience and three original looping tracks.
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

    let mut tracks = Vec::new();
    for track in 0..3 {
        let samples = generate_music(track);
        let wav = wav_bytes(&samples);
        let handle = sources.add(AudioSource {
            bytes: Arc::from(wav.as_slice()),
        });
        let settings = PlaybackSettings::LOOP
            .with_volume(Volume::Linear(0.18))
            .paused();
        let entity = commands.spawn((AudioPlayer::new(handle), settings)).id();
        tracks.push(entity);
    }
    commands.insert_resource(MusicTracks {
        entities: tracks,
        selected: 0,
    });
}

pub fn update_music(
    input: Res<ButtonInput<KeyCode>>,
    mut music: ResMut<MusicTracks>,
    sinks: Query<(Entity, &AudioSink)>,
) {
    for (key, track) in [
        (KeyCode::Digit1, 0usize),
        (KeyCode::Digit2, 1),
        (KeyCode::Digit3, 2),
    ] {
        if input.just_pressed(key) {
            music.selected = track;
        }
    }
    for (entity, sink) in &sinks {
        if let Some(index) = music.entities.iter().position(|&id| id == entity) {
            if index == music.selected {
                sink.play();
            } else {
                sink.pause();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_tracks_are_distinct_and_seam_faded() {
        for track in 0..3 {
            let samples = generate_music(track);
            assert_eq!(samples.len(), (SAMPLE_RATE as f32 * DURATION_S) as usize);
            assert!(samples.iter().any(|(left, _)| left.abs() > 0.01));
            assert!(samples[0].0.abs() < 0.001);
            assert!(samples.last().unwrap().0.abs() < 0.001);
        }
        assert_ne!(generate_music(0)[10_000], generate_music(1)[10_000]);
        assert_ne!(generate_music(1)[10_000], generate_music(2)[10_000]);
    }
}
