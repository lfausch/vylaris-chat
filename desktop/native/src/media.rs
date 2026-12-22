//! Bilder, Sprachnachrichten (Aufnahme als MP3, Wiedergabe aller Formate der Webversion) und
//! die Anmeldung über den Browser.
use std::io::{Cursor, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use sha2::{Digest, Sha256};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

pub type Pixels = SharedPixelBuffer<Rgba8Pixel>;

/// Bild verkleinert dekodieren. Grenzen schützen vor Bildern, die den Speicher sprengen.
pub fn picture(data: &[u8], max: u32) -> Option<Pixels> {
    let mut reader = image::ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let img = if img.width() > max || img.height() > max { img.thumbnail(max, max) } else { img };
    let rgba = img.to_rgba8();
    Some(Pixels::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height()))
}

// ------------------------------------------------------------------ Aufnahme

pub struct Recorder {
    stream: cpal::Stream,
    samples: Arc<Mutex<Vec<i16>>>,
    rate: u32,
    pub started: Instant,
}

impl Recorder {
    pub fn start() -> Result<Self, String> {
        let device = cpal::default_host().default_input_device().ok_or("Kein Mikrofon gefunden.")?;
        let config = device.default_input_config().map_err(|e| format!("Mikrofon nicht verfügbar ({e})."))?;
        let samples = Arc::new(Mutex::new(Vec::new()));
        let channels = usize::from(config.channels());
        let rate = config.sample_rate();
        let stream = match config.sample_format() {
            SampleFormat::F32 => input::<f32>(&device, config.into(), channels, samples.clone()),
            SampleFormat::I16 => input::<i16>(&device, config.into(), channels, samples.clone()),
            SampleFormat::I32 => input::<i32>(&device, config.into(), channels, samples.clone()),
            SampleFormat::U16 => input::<u16>(&device, config.into(), channels, samples.clone()),
            _ => return Err("Das Format des Mikrofons wird nicht unterstützt.".into()),
        }?;
        stream.play().map_err(|e| format!("Die Aufnahme konnte nicht starten ({e})."))?;
        Ok(Self { stream, samples, rate, started: Instant::now() })
    }

    /// Aufnahme beenden: (MP3, Dauer in Millisekunden).
    pub fn finish(self) -> Result<(Vec<u8>, u64), String> {
        drop(self.stream);
        let samples = std::mem::take(&mut *self.samples.lock().map_err(|_| "Aufnahme fehlgeschlagen.")?);
        if samples.len() < self.rate as usize / 3 {
            return Err("Die Aufnahme ist zu kurz.".into());
        }
        let duration = samples.len() as u64 * 1000 / u64::from(self.rate);
        Ok((mp3(&samples, self.rate)?, duration))
    }
}

fn input<T>(device: &cpal::Device, config: cpal::StreamConfig, channels: usize, out: Arc<Mutex<Vec<i16>>>) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    // Höchstens etwa zehn Minuten im Speicher halten.
    let limit = config.sample_rate as usize * 600;
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let Ok(mut out) = out.lock() else { return };
                for frame in data.chunks(channels.max(1)) {
                    if out.len() < limit {
                        let mono = frame.iter().map(|s| f32::from_sample_(*s)).sum::<f32>() / frame.len() as f32;
                        out.push((mono.clamp(-1.0, 1.0) * 32767.0) as i16);
                    }
                }
            },
            |_| {},
            None,
        )
        .map_err(|e| format!("Mikrofon nicht verfügbar ({e})."))
}

/// Auf eine vom MP3-Kodierer unterstützte Abtastrate umrechnen.
fn resample(samples: &[i16], from: u32, to: u32) -> Vec<i16> {
    if from == to || samples.is_empty() {
        return samples.to_vec();
    }
    let len = (samples.len() as u64 * u64::from(to) / u64::from(from)) as usize;
    (0..len)
        .map(|i| {
            let pos = i as f64 * f64::from(from) / f64::from(to);
            let a = pos as usize;
            let b = (a + 1).min(samples.len() - 1);
            let t = pos - a as f64;
            (f64::from(samples[a]) * (1.0 - t) + f64::from(samples[b]) * t) as i16
        })
        .collect()
}

fn mp3(samples: &[i16], rate: u32) -> Result<Vec<u8>, String> {
    let target = if [32_000, 44_100, 48_000].contains(&rate) { rate } else { 48_000 };
    let samples = resample(samples, rate, target);
    let config = shine_rs::Mp3EncoderConfig::new().sample_rate(target).bitrate(64).channels(1).stereo_mode(shine_rs::StereoMode::Mono);
    let fail = |e: shine_rs::EncoderError| format!("Die Aufnahme konnte nicht gespeichert werden ({e}).");
    let mut encoder = shine_rs::Mp3Encoder::new(config).map_err(fail)?;
    let mut out: Vec<u8> = encoder.encode_interleaved(&samples).map_err(fail)?.concat();
    out.extend(encoder.finish().map_err(fail)?);
    Ok(out)
}

// ---------------------------------------------------------------- Wiedergabe

pub struct Player {
    _stream: cpal::Stream,
    pub done: Arc<AtomicBool>,
}

/// Audiodaten dekodieren: (Kanäle, Abtastrate, verschachtelte Werte).
pub fn decode(data: Vec<u8>) -> Result<(usize, u32, Vec<f32>), String> {
    let bad = || "Die Sprachnachricht kann nicht abgespielt werden.".to_string();
    let stream = MediaSourceStream::new(Box::new(Cursor::new(data)), Default::default());
    let mut format = symphonia::default::get_probe().probe(&Hint::new(), stream, FormatOptions::default(), MetadataOptions::default()).map_err(|_| bad())?;
    let track = format.default_track(TrackType::Audio).ok_or_else(bad)?;
    let id = track.id;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or_else(bad)?.clone();
    let mut channels = params.channels.as_ref().map(|c| c.count()).unwrap_or(1).clamp(1, 2);
    let mut rate = params.sample_rate.unwrap_or(48_000);
    let mut out: Vec<f32> = Vec::new();
    // Eine Stunde in Stereo ist mehr als jede Sprachnachricht.
    let limit = 48_000 * 2 * 3600;
    if params.codec == CODEC_ID_OPUS {
        // Browser nehmen meist Opus auf.
        rate = 48_000;
        let mut opus = opus_decoder::OpusDecoder::new(rate, channels).map_err(|_| bad())?;
        let mut frame = vec![0f32; opus_decoder::OpusDecoder::MAX_FRAME_SIZE_48K * channels];
        while let Ok(Some(packet)) = format.next_packet() {
            if packet.track_id == id && out.len() < limit {
                if let Ok(n) = opus.decode_float(&packet.data, &mut frame, false) {
                    out.extend_from_slice(&frame[..n * channels]);
                }
            }
        }
    } else {
        let mut decoder = symphonia::default::get_codecs().make_audio_decoder(&params, &AudioDecoderOptions::default()).map_err(|_| bad())?;
        let mut frame: Vec<f32> = Vec::new();
        while let Ok(Some(packet)) = format.next_packet() {
            if packet.track_id != id || out.len() >= limit {
                continue;
            }
            if let Ok(buffer) = decoder.decode(&packet) {
                channels = buffer.spec().channels().count().max(1);
                rate = buffer.spec().rate();
                frame.resize(buffer.samples_interleaved(), 0.0);
                buffer.copy_to_slice_interleaved(&mut frame);
                out.extend_from_slice(&frame);
            }
        }
    }
    if out.is_empty() {
        return Err(bad());
    }
    Ok((channels, rate, out))
}

impl Player {
    pub fn start(data: Vec<u8>) -> Result<Self, String> {
        let (channels, rate, samples) = decode(data)?;
        let device = cpal::default_host().default_output_device().ok_or("Kein Lautsprecher gefunden.")?;
        let config = device.default_output_config().map_err(|e| format!("Keine Tonausgabe ({e})."))?;
        let done = Arc::new(AtomicBool::new(false));
        let source = Source { samples, channels, step: f64::from(rate) / f64::from(config.sample_rate()), position: 0.0, done: done.clone() };
        let out = usize::from(config.channels());
        let stream = match config.sample_format() {
            SampleFormat::F32 => output::<f32>(&device, config.into(), out, source),
            SampleFormat::I16 => output::<i16>(&device, config.into(), out, source),
            SampleFormat::I32 => output::<i32>(&device, config.into(), out, source),
            SampleFormat::U16 => output::<u16>(&device, config.into(), out, source),
            _ => return Err("Das Format der Tonausgabe wird nicht unterstützt.".into()),
        }?;
        stream.play().map_err(|e| format!("Die Wiedergabe konnte nicht starten ({e})."))?;
        Ok(Self { _stream: stream, done })
    }
}

struct Source {
    samples: Vec<f32>,
    channels: usize,
    step: f64,
    position: f64,
    done: Arc<AtomicBool>,
}

fn output<T>(device: &cpal::Device, config: cpal::StreamConfig, channels: usize, mut source: Source) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                for frame in data.chunks_mut(channels.max(1)) {
                    let at = source.position as usize * source.channels;
                    for (i, sample) in frame.iter_mut().enumerate() {
                        let value = source.samples.get(at + i.min(source.channels - 1)).copied().unwrap_or(0.0);
                        *sample = T::from_sample_(value);
                    }
                    if at >= source.samples.len() {
                        source.done.store(true, Ordering::Relaxed);
                    }
                    source.position += source.step;
                }
            },
            |_| {},
            None,
        )
        .map_err(|e| format!("Keine Tonausgabe ({e})."))
}

// ------------------------------------------------------- Anmeldung im Browser

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn random() -> Result<String, String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|_| "Kein Zufallsgenerator verfügbar.")?;
    Ok(hex(&b))
}

/// Öffnet den Browser und wartet auf den Einmalcode: (Code, Prüfwert). Nur der lokale Rechner kann antworten.
pub fn browser_login(base: &str, cancel: &AtomicBool) -> Result<(String, String), String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Kein lokaler Anschluss frei ({e})."))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let (verifier, state) = (random()?, random()?);
    let challenge = hex(&Sha256::digest(verifier.as_bytes()));
    let url = format!("{}/app-login?port={port}&challenge={challenge}&state={state}", base.trim_end_matches('/'));
    open::that_detached(&url).map_err(|_| "Der Browser konnte nicht geöffnet werden.")?;
    let deadline = Instant::now() + Duration::from_secs(300);
    while Instant::now() < deadline && !cancel.load(Ordering::Relaxed) {
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buffer = [0u8; 4096];
        let n = stream.read(&mut buffer).unwrap_or(0);
        let request = String::from_utf8_lossy(&buffer[..n]);
        let query = request.split_whitespace().nth(1).and_then(|t| t.split_once('?')).map(|x| x.1).unwrap_or("");
        let value = |key: &str| query.split('&').find_map(|p| p.strip_prefix(key)?.strip_prefix('=')).unwrap_or("").to_string();
        let (code, got) = (value("code"), value("state"));
        let ok = got == state && !code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric());
        let body = if ok { "Angemeldet. Du kannst dieses Fenster schliessen und zur App zurückkehren." } else { "Ungültige Anfrage." };
        let _ = write!(
            stream,
            "HTTP/1.1 {}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            if ok { "200 OK" } else { "400 Bad Request" },
            body.len()
        );
        if ok {
            return Ok((code, verifier));
        }
    }
    Err("Die Anmeldung im Browser wurde nicht abgeschlossen.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aufnahme_als_mp3_ist_abspielbar() {
        let tone: Vec<i16> = (0..16_000).map(|i| ((i as f32 * 0.17).sin() * 8000.0) as i16).collect();
        let data = mp3(&tone, 16_000).unwrap();
        let (channels, rate, samples) = decode(data).unwrap();
        assert_eq!((channels, rate), (1, 48_000));
        assert!(samples.len() > 40_000 && samples.iter().any(|s| s.abs() > 0.1));
    }
}
