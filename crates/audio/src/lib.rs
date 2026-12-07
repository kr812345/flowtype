//! Microphone capture and WAV helpers. Samples leaving this crate are mono f32
//! at 16 kHz. A microphone stream exists only while a `Microphone` value is alive.

use std::path::Path;

pub fn read_wav_mono16k(path: &Path) -> Result<Vec<f32>, String> {
    let mut reader = hound::WavReader::open(path).map_err(|err| err.to_string())?;
    let spec = reader.spec();
    let samples = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<Vec<_>, _>>().map_err(|err| err.to_string())?,
        hound::SampleFormat::Int => {
            let scale = 2f32.powi(spec.bits_per_sample.min(31) as i32 - 1).max(1.0);
            reader.samples::<i32>().map(|sample| sample.map(|value| value as f32 / scale)).collect::<Result<Vec<_>, _>>().map_err(|err| err.to_string())?
        }
    };
    let mono = downmix(&samples, spec.channels as usize);
    Ok(resample(&mono, spec.sample_rate, 16_000))
}

pub fn resample(input: &[f32], from_hz: u32, to_hz: u32) -> Vec<f32> {
    if input.is_empty() || from_hz == 0 || to_hz == 0 || from_hz == to_hz {
        return input.to_vec();
    }
    let step = from_hz as f64 / to_hz as f64;
    let out_len = (input.len() as f64 / step).floor() as usize;
    (0..out_len)
        .map(|index| {
            let position = index as f64 * step;
            let left = position.floor() as usize;
            let blend = (position - left as f64) as f32;
            let a = input.get(left).copied().unwrap_or(0.0);
            let b = input.get(left + 1).copied().unwrap_or(a);
            a + (b - a) * blend
        })
        .collect()
}

fn downmix(samples: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return samples.to_vec();
    }
    samples.chunks(channels).map(|frame| frame.iter().sum::<f32>() / channels as f32).collect()
}

#[cfg(not(windows))]
mod capture {
    pub struct Microphone;

    pub fn devices() -> Result<Vec<String>, String> {
        Err("Microphone capture requires Windows.".into())
    }

    impl Microphone {
        pub fn start(_device: Option<&str>) -> Result<Self, String> {
            Err("Microphone capture requires Windows.".into())
        }
        pub fn finish(self) -> Result<Vec<f32>, String> {
            Err("Microphone capture requires Windows.".into())
        }
    }
}

#[cfg(windows)]
mod capture {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use rtrb::{Consumer, Producer};
    use std::sync::{atomic::{AtomicBool, Ordering}, Arc};

    pub struct Microphone {
        stream: Option<cpal::Stream>,
        consumer: Consumer<f32>,
        rate: u32,
    }

    pub fn devices() -> Result<Vec<String>, String> {
        let host = cpal::default_host();
        let names = host.input_devices().map_err(|err| err.to_string())?.filter_map(|device| device.name().ok()).collect::<Vec<_>>();
        if names.is_empty() { Err("No microphone is available.".into()) } else { Ok(names) }
    }

    impl Microphone {
        pub fn start(device_name: Option<&str>) -> Result<Self, String> {
            let host = cpal::default_host();
            let device = match device_name {
                Some(name) => host.input_devices().map_err(|err| err.to_string())?.find(|device| device.name().ok().as_deref() == Some(name)).ok_or_else(|| format!("Microphone not found: {name}"))?,
                None => host.default_input_device().ok_or("No default microphone is available.")?,
            };
            let supported = device.default_input_config().map_err(|err| err.to_string())?;
            let rate = supported.sample_rate().0;
            let channels = supported.channels() as usize;
            let format = supported.sample_format();
            let config: cpal::StreamConfig = supported.into();
            match format {
                cpal::SampleFormat::F32 => open::<f32>(device, config, rate, channels),
                cpal::SampleFormat::I16 => open::<i16>(device, config, rate, channels),
                cpal::SampleFormat::U16 => open::<u16>(device, config, rate, channels),
                other => Err(format!("Unsupported microphone sample format: {other}")),
            }
        }

        pub fn finish(mut self) -> Result<Vec<f32>, String> {
            self.stream.take();
            let mut captured = Vec::new();
            while let Ok(sample) = self.consumer.pop() {
                captured.push(sample);
            }
            Ok(super::resample(&captured, self.rate, 16_000))
        }
    }

    trait AsF32: cpal::SizedSample + Send + 'static { fn as_f32(self) -> f32; }
    impl AsF32 for f32 { fn as_f32(self) -> f32 { self } }
    impl AsF32 for i16 { fn as_f32(self) -> f32 { self as f32 / i16::MAX as f32 } }
    impl AsF32 for u16 { fn as_f32(self) -> f32 { (self as f32 / u16::MAX as f32) * 2.0 - 1.0 } }

    fn open<T: AsF32>(device: cpal::Device, config: cpal::StreamConfig, rate: u32, channels: usize) -> Result<Microphone, String> {
        let (producer, consumer) = rtrb::RingBuffer::new(rate as usize * 60);
        let overflow = Arc::new(AtomicBool::new(false));
            let stream = build::<T>(device, &config, channels, producer, Arc::clone(&overflow))?;
            stream.play().map_err(|err| err.to_string())?;
            Ok(Microphone { stream: Some(stream), consumer, rate })
    }

    fn build<T: AsF32>(device: cpal::Device, config: &cpal::StreamConfig, channels: usize, mut producer: Producer<f32>, overflow: Arc<AtomicBool>) -> Result<cpal::Stream, String> {
        device.build_input_stream(
            config,
            move |data: &[T], _| {
                for frame in data.chunks(channels.max(1)) {
                    let sample = frame.first().copied().map(AsF32::as_f32).unwrap_or(0.0);
                    if producer.push(sample).is_err() { overflow.store(true, Ordering::Relaxed); }
                }
            },
            |err| eprintln!("microphone error: {err}"),
            None,
        ).map_err(|err| err.to_string())
    }
}

pub use capture::{devices, Microphone};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampling_halves_a_48k_second() {
        let input = vec![0.0; 48_000];
        assert_eq!(resample(&input, 48_000, 16_000).len(), 16_000);
    }

    #[test]
    fn stereo_wav_becomes_mono_16k() {
        let path = std::env::temp_dir().join("flowtype-audio-test.wav");
        let spec = hound::WavSpec { channels: 2, sample_rate: 16_000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..16_000 {
            writer.write_sample(8_000i16).unwrap();
            writer.write_sample(-8_000i16).unwrap();
        }
        writer.finalize().unwrap();
        let audio = read_wav_mono16k(&path).unwrap();
        assert_eq!(audio.len(), 16_000);
        assert!(audio.iter().all(|sample| sample.abs() < 0.01));
        let _ = std::fs::remove_file(path);
    }
}
