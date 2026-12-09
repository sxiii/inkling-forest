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

use crate::world::heightmap::{LAKE, VOLCANO_CENTER, waterfall_location};

const SAMPLE_RATE: u32 = 32000;
const DURATION_S: f32 = 18.0;
const FEATURE_SOUND_DURATION_S: f32 = 8.0;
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
        let bpm = match track {
            0 => 92.0,
            1 => 84.0,
            _ => 68.0,
        };
        let beat = t * bpm / 60.0;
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
                let melody = [1.0, 1.5, 2.0, 2.67, 2.0, 1.78, 1.5, 1.0];
                let note = root * melody[(step + bar * 3) % melody.len()] * 2.0;
                let phase = t * note * std::f32::consts::TAU;
                let attack = (beat.fract() / 0.018).clamp(0.0, 1.0);
                let release = (1.0 - beat.fract()).clamp(0.0, 1.0);
                let envelope = attack.min((release / 0.54).clamp(0.0, 1.0));
                let bell = (phase + 2.1 * (phase * 2.0).sin()).sin() + 0.22 * (phase * 3.01).sin();
                let bass_phase = t * root * 0.5 * std::f32::consts::TAU;
                let bass = bass_phase.sin() + 0.18 * (bass_phase * 2.0).sin();
                let syncopation = if step == 3 || step == 7 { 0.72 } else { 1.0 };
                sample = (bell * envelope * syncopation * 0.145 + bass * 0.075)
                    * (0.82 + 0.18 * (t * 0.13 * std::f32::consts::TAU).sin());
            }
            _ => {
                let chord = [
                    root * 0.5,
                    root * 0.75,
                    root,
                    root * 1.5,
                    root * scale[(bar + 3) % scale.len()],
                ];
                let swell = 0.62 + 0.38 * (t * 0.055 * std::f32::consts::TAU).sin();
                for (voice, frequency) in chord.into_iter().enumerate() {
                    let phase = t * frequency * std::f32::consts::TAU;
                    let slow_detune = 1.0 + voice as f32 * 0.0012;
                    sample += ((phase * slow_detune).sin()
                        + 0.32 * (phase * 2.0 + 0.3).sin()
                        + 0.12 * (phase * 3.0).sin())
                        * swell;
                }
                let melody = [0, 3, 5, 2, 4, 1, 5, 3];
                let lead = root * scale[melody[(step + bar * 2) % melody.len()]] * 2.0;
                let vibrato = 1.0 + 0.003 * (t * 4.2 * std::f32::consts::TAU).sin();
                let lead_env = (1.0 - beat.fract()).powi(2) * 0.5;
                sample += (t * lead * vibrato * std::f32::consts::TAU).sin() * lead_env;
                sample *= 0.018;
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

fn generate_feature_sound(lava: bool) -> Vec<(f32, f32)> {
    let n = (SAMPLE_RATE as f32 * FEATURE_SOUND_DURATION_S) as usize;
    let mut rng = SmallRng::seed_from_u64(if lava { 0x1AAA_2026 } else { 0xA73E_2026 });
    let mut low = 0.0f32;
    let mut very_low = 0.0f32;
    let mut next_bubble = 0.28f32;
    let mut bubble_age = 1.0f32;
    let mut bubble_duration = 0.24f32;
    let mut bubble_frequency = 230.0f32;
    let mut bubble_phase = 0.0f32;
    let mut samples = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE as f32;
        let noise = rng.random::<f32>() * 2.0 - 1.0;
        low += (if lava { 0.006 } else { 0.025 }) * (noise - low);
        very_low += 0.0015 * (low - very_low);

        let sample = if lava {
            let rumble =
                very_low * 0.52 + low * (0.32 + 0.10 * (t * 0.31 * std::f32::consts::TAU).sin());
            let crackle = if noise > 0.91 {
                (noise - 0.91) * 1.2
            } else {
                0.0
            };
            rumble + crackle
        } else {
            if t >= next_bubble {
                bubble_frequency = 155.0 + rng.random::<f32>() * 245.0;
                bubble_duration = 0.16 + rng.random::<f32>() * 0.25;
                bubble_age = 0.0;
                next_bubble = t + 0.22 + rng.random::<f32>() * 0.48;
            }
            bubble_age += 1.0 / SAMPLE_RATE as f32;
            bubble_phase += (bubble_frequency - bubble_age * 240.0).max(70.0)
                * std::f32::consts::TAU
                / SAMPLE_RATE as f32;
            let bubble_envelope = (-bubble_age * 13.0).exp()
                * (1.0 - smoothstep(bubble_duration * 0.65, bubble_duration, bubble_age));
            let gurgle = (t * 126.0 * std::f32::consts::TAU
                + (t * 0.31 * std::f32::consts::TAU).sin() * 1.8)
                .sin()
                * 0.045
                + (t * 191.0 * std::f32::consts::TAU
                    + (t * 0.19 * std::f32::consts::TAU).sin() * 1.1)
                    .sin()
                    * 0.022;
            let soft_flow = low * 0.28 + very_low * 0.24 + (low - very_low) * 0.08;
            soft_flow + gurgle + bubble_phase.sin() * bubble_envelope * 0.11
        };
        let fade_in = smoothstep(0.0, 0.35, t);
        let fade_out = smoothstep(0.0, 0.35, FEATURE_SOUND_DURATION_S - t);
        let sample = sample * fade_in.min(fade_out);
        let pan = if lava {
            0.97
        } else {
            1.0 + 0.015 * (t * 0.2).sin()
        };
        samples.push((sample, sample * pan));
    }
    samples
}

#[derive(Component)]
pub struct ProximitySound {
    pub position: Vec3,
    pub radius: f32,
    pub max_volume: f32,
}

fn proximity_gain(distance: f32, radius: f32) -> f32 {
    let proximity = (1.0 - distance / radius.max(0.001)).clamp(0.0, 1.0);
    proximity * proximity * (3.0 - 2.0 * proximity)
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

    let water_handle = sources.add(AudioSource {
        bytes: Arc::from(wav_bytes(&generate_feature_sound(false)).as_slice()),
    });
    let lava_handle = sources.add(AudioSource {
        bytes: Arc::from(wav_bytes(&generate_feature_sound(true)).as_slice()),
    });
    let (fall_x, fall_z) = waterfall_location();
    for (handle, position, radius, max_volume) in [
        (
            water_handle.clone(),
            Vec3::new(LAKE.0, 0.0, LAKE.1),
            430.0,
            0.24,
        ),
        (
            water_handle.clone(),
            Vec3::new(fall_x, 0.0, fall_z),
            560.0,
            0.42,
        ),
        (water_handle, Vec3::new(2200.0, 0.0, 3030.0), 380.0, 0.26),
        (
            lava_handle,
            Vec3::new(VOLCANO_CENTER.0, 0.0, VOLCANO_CENTER.1),
            520.0,
            0.40,
        ),
    ] {
        commands.spawn((
            AudioPlayer::new(handle),
            PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0)),
            ProximitySound {
                position,
                radius,
                max_volume,
            },
        ));
    }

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

pub fn update_proximity_audio(
    rig: Res<crate::camera::CameraRig>,
    mut sounds: Query<(Entity, &mut AudioSink, &ProximitySound)>,
) {
    let listener = Vec3::from_array(rig.pos);
    for (_, mut sink, sound) in &mut sounds {
        let distance = listener.distance(sound.position);
        sink.set_volume(Volume::Linear(
            sound.max_volume * proximity_gain(distance, sound.radius),
        ));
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
        let tracks = [generate_music(0), generate_music(1), generate_music(2)];
        assert_ne!(tracks[0][10_000], tracks[1][10_000]);
        assert_ne!(tracks[1][10_000], tracks[2][10_000]);
        let rms = |track: &[(f32, f32)]| {
            (track
                .iter()
                .map(|(left, right)| left * left + right * right)
                .sum::<f32>()
                / (track.len() * 2) as f32)
                .sqrt()
        };
        assert!((rms(&tracks[1]) - rms(&tracks[2])).abs() > 0.005);
    }

    #[test]
    fn feature_sounds_are_distinct_loopable_and_seam_faded() {
        let water = generate_feature_sound(false);
        let lava = generate_feature_sound(true);
        assert_eq!(
            water.len(),
            (SAMPLE_RATE as f32 * FEATURE_SOUND_DURATION_S) as usize
        );
        assert!(water.iter().any(|(left, _)| left.abs() > 0.02));
        assert!(lava.iter().any(|(left, _)| left.abs() > 0.02));
        assert!(water[0].0.abs() < 0.001);
        assert!(water.last().unwrap().0.abs() < 0.001);
        assert!(lava[0].0.abs() < 0.001);
        assert!(lava.last().unwrap().0.abs() < 0.001);
        assert_ne!(water[1000], lava[1000]);
    }

    #[test]
    fn water_sound_is_gentle_without_hissy_high_frequency_energy() {
        let water = generate_feature_sound(false);
        let rms =
            (water.iter().map(|(left, _)| left * left).sum::<f32>() / water.len() as f32).sqrt();
        let high_frequency_rms = (water
            .windows(2)
            .map(|pair| (pair[1].0 - pair[0].0).powi(2))
            .sum::<f32>()
            / (water.len() - 1) as f32)
            .sqrt();
        assert!(rms > 0.015, "water sound should remain clearly audible");
        assert!(
            high_frequency_rms / rms < 0.20,
            "water sound contains too much hiss: high frequency ratio {}",
            high_frequency_rms / rms
        );
    }

    #[test]
    fn proximity_audio_fades_to_silence_outside_its_radius() {
        assert_eq!(proximity_gain(100.0, 100.0), 0.0);
        assert!(proximity_gain(50.0, 100.0) > 0.0);
        assert_eq!(proximity_gain(0.0, 100.0), 1.0);
        assert_eq!(proximity_gain(10.0, 0.0), 0.0);
    }
}
