use rustfft::{num_complex::Complex, FftPlanner};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    WAVEFORMATEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};

pub const AUDIO_WAVE_COLS: usize = 52;

#[derive(Debug, Clone)]
pub struct AudioSnapshot {
    pub bass: f32,
    pub mid: f32,
    pub high: f32,
    pub bass_wave: Vec<f32>,
    pub mid_wave: Vec<f32>,
    pub high_wave: Vec<f32>,
    pub active: bool,
    pub has_sound: bool,
}

impl Default for AudioSnapshot {
    fn default() -> Self {
        Self {
            bass: 0.0,
            mid: 0.0,
            high: 0.0,
            bass_wave: vec![0.0; AUDIO_WAVE_COLS],
            mid_wave: vec![0.0; AUDIO_WAVE_COLS],
            high_wave: vec![0.0; AUDIO_WAVE_COLS],
            active: false,
            has_sound: false,
        }
    }
}

pub struct AudioEngine {
    shared: Arc<Mutex<AudioSnapshot>>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl AudioEngine {
    pub fn start() -> Self {
        let shared = Arc::new(Mutex::new(AudioSnapshot::default()));
        let paused = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));

        let bg = Arc::clone(&shared);
        let p_bg = Arc::clone(&paused);
        let s_bg = Arc::clone(&stop);

        thread::spawn(move || {
            run_wasapi_loop(bg, p_bg, s_bg);
        });
        Self {
            shared,
            paused,
            stop,
        }
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> AudioSnapshot {
        self.shared
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn default_device_id(enumerator: &IMMDeviceEnumerator) -> Option<String> {
    unsafe {
        let dev = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let pw = dev.GetId().ok()?;
        let s = pw.to_string().ok();
        CoTaskMemFree(Some(pw.0 as *const _));
        s
    }
}

fn run_wasapi_loop(
    shared: Arc<Mutex<AudioSnapshot>>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let mut bass_ring = VecDeque::from(vec![0.0f32; AUDIO_WAVE_COLS]);
    let mut mid_ring = VecDeque::from(vec![0.0f32; AUDIO_WAVE_COLS]);
    let mut high_ring = VecDeque::from(vec![0.0f32; AUDIO_WAVE_COLS]);

    let mut smooth_bass = 0.0f32;
    let mut smooth_mid = 0.0f32;
    let mut smooth_high = 0.0f32;

    let mut planner = FftPlanner::<f32>::new();
    let fft_len = 1024usize;
    let fft = planner.plan_fft_forward(fft_len);
    let mut sample_buf: VecDeque<f32> = VecDeque::with_capacity(fft_len * 2);

    while !stop.load(Ordering::Relaxed) {
        if paused.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(250));
            continue;
        }
        if capture_session(
            &shared,
            &paused,
            &stop,
            &fft,
            fft_len,
            &mut sample_buf,
            &mut smooth_bass,
            &mut smooth_mid,
            &mut smooth_high,
            &mut bass_ring,
            &mut mid_ring,
            &mut high_ring,
        )
        .is_err()
        {
            smooth_bass *= 0.85;
            smooth_mid *= 0.85;
            smooth_high *= 0.85;
            push_rings(
                &shared,
                smooth_bass,
                smooth_mid,
                smooth_high,
                &mut bass_ring,
                &mut mid_ring,
                &mut high_ring,
                false,
            );
            thread::sleep(Duration::from_millis(600));
        }
    }

    unsafe {
        CoUninitialize();
    }
}

#[allow(clippy::too_many_arguments)]
fn capture_session(
    shared: &Arc<Mutex<AudioSnapshot>>,
    paused: &Arc<AtomicBool>,
    stop: &Arc<AtomicBool>,
    fft: &Arc<dyn rustfft::Fft<f32>>,
    fft_len: usize,
    sample_buf: &mut VecDeque<f32>,
    smooth_bass: &mut f32,
    smooth_mid: &mut f32,
    smooth_high: &mut f32,
    bass_ring: &mut VecDeque<f32>,
    mid_ring: &mut VecDeque<f32>,
    high_ring: &mut VecDeque<f32>,
) -> windows::core::Result<()> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let current_dev_id = default_device_id(&enumerator);
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let audio_client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let fmt_ptr: *mut WAVEFORMATEX = audio_client.GetMixFormat()?;
        if fmt_ptr.is_null() {
            return Err(windows::core::Error::from_win32());
        }
        let fmt = *fmt_ptr;
        let sample_rate = fmt.nSamplesPerSec.max(8000) as f32;
        let channels = fmt.nChannels.max(1) as usize;
        let bits = fmt.wBitsPerSample;

        let hns_duration = 500_000i64;
        let init_res = audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            hns_duration,
            0,
            fmt_ptr,
            None,
        );
        CoTaskMemFree(Some(fmt_ptr as *const _));
        init_res?;

        let capture: IAudioCaptureClient = audio_client.GetService()?;
        audio_client.Start()?;

        let mut fft_scratch = vec![Complex::new(0.0f32, 0.0f32); fft_len];
        let mut last_dev_check = Instant::now();

        while !stop.load(Ordering::Relaxed) {
            if paused.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(200));
                continue;
            }

            // Detect default audio output device hot-switching (headphones / Bluetooth) every 2s
            if last_dev_check.elapsed() >= Duration::from_secs(2) {
                last_dev_check = Instant::now();
                let new_id = default_device_id(&enumerator);
                if new_id != current_dev_id {
                    let _ = audio_client.Stop();
                    return Ok(());
                }
            }

            thread::sleep(Duration::from_millis(30));

            let mut packet_len = capture.GetNextPacketSize()?;
            let mut got_audio = false;

            while packet_len > 0 {
                let mut data_ptr = std::ptr::null_mut();
                let mut num_frames = 0u32;
                let mut flags = 0u32;

                capture.GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)?;

                let silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0;
                if silent || data_ptr.is_null() {
                    for _ in 0..num_frames.min(512) {
                        if sample_buf.len() >= fft_len {
                            sample_buf.pop_front();
                        }
                        sample_buf.push_back(0.0);
                    }
                } else {
                    got_audio = true;
                    let frames = num_frames as usize;
                    if bits == 32 {
                        let floats =
                            std::slice::from_raw_parts(data_ptr as *const f32, frames * channels);
                        for f in 0..frames {
                            let mut mono = 0.0f32;
                            for ch in 0..channels {
                                mono += floats[f * channels + ch];
                            }
                            mono /= channels as f32;
                            if sample_buf.len() >= fft_len {
                                sample_buf.pop_front();
                            }
                            sample_buf.push_back(mono);
                        }
                    } else if bits == 16 {
                        let ints =
                            std::slice::from_raw_parts(data_ptr as *const i16, frames * channels);
                        for f in 0..frames {
                            let mut mono = 0.0f32;
                            for ch in 0..channels {
                                mono += ints[f * channels + ch] as f32 / 32768.0;
                            }
                            mono /= channels as f32;
                            if sample_buf.len() >= fft_len {
                                sample_buf.pop_front();
                            }
                            sample_buf.push_back(mono);
                        }
                    }
                }

                capture.ReleaseBuffer(num_frames)?;
                packet_len = capture.GetNextPacketSize()?;
            }

            if sample_buf.len() >= fft_len && got_audio {
                for (i, &s) in sample_buf.iter().take(fft_len).enumerate() {
                    let w = 0.5
                        * (1.0
                            - (2.0 * std::f32::consts::PI * i as f32 / (fft_len as f32 - 1.0))
                                .cos());
                    fft_scratch[i] = Complex::new(s * w, 0.0);
                }
                fft.process(&mut fft_scratch);

                let bin_hz = sample_rate / fft_len as f32;
                let half = fft_len / 2;
                let mut b_sum = 0.0f32;
                let mut b_cnt = 0.0f32;
                let mut m_sum = 0.0f32;
                let mut m_cnt = 0.0f32;
                let mut h_sum = 0.0f32;
                let mut h_cnt = 0.0f32;

                for (k, bin) in fft_scratch.iter().enumerate().take(half).skip(1) {
                    let hz = k as f32 * bin_hz;
                    let mag = bin.norm() / (fft_len as f32 * 0.25);
                    if (25.0..250.0).contains(&hz) {
                        b_sum += mag;
                        b_cnt += 1.0;
                    } else if (250.0..2500.0).contains(&hz) {
                        m_sum += mag;
                        m_cnt += 1.0;
                    } else if (2500.0..=15000.0).contains(&hz) {
                        h_sum += mag;
                        h_cnt += 1.0;
                    }
                }

                let raw_b = ((b_sum / b_cnt.max(1.0)) * 5.2).sqrt().clamp(0.0, 1.0);
                let raw_m = ((m_sum / m_cnt.max(1.0)) * 7.5).sqrt().clamp(0.0, 1.0);
                let raw_h = ((h_sum / h_cnt.max(1.0)) * 12.0).sqrt().clamp(0.0, 1.0);

                *smooth_bass = if raw_b > *smooth_bass {
                    *smooth_bass * 0.35 + raw_b * 0.65
                } else {
                    *smooth_bass * 0.80 + raw_b * 0.20
                };
                *smooth_mid = if raw_m > *smooth_mid {
                    *smooth_mid * 0.35 + raw_m * 0.65
                } else {
                    *smooth_mid * 0.80 + raw_m * 0.20
                };
                *smooth_high = if raw_h > *smooth_high {
                    *smooth_high * 0.35 + raw_h * 0.65
                } else {
                    *smooth_high * 0.80 + raw_h * 0.20
                };
            } else {
                *smooth_bass *= 0.80;
                *smooth_mid *= 0.80;
                *smooth_high *= 0.80;
                if *smooth_bass < 0.005 {
                    *smooth_bass = 0.0;
                }
                if *smooth_mid < 0.005 {
                    *smooth_mid = 0.0;
                }
                if *smooth_high < 0.005 {
                    *smooth_high = 0.0;
                }
            }

            push_rings(
                shared,
                *smooth_bass,
                *smooth_mid,
                *smooth_high,
                bass_ring,
                mid_ring,
                high_ring,
                true,
            );
        }

        let _ = audio_client.Stop();
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn push_rings(
    shared: &Arc<Mutex<AudioSnapshot>>,
    bass: f32,
    mid: f32,
    high: f32,
    bass_ring: &mut VecDeque<f32>,
    mid_ring: &mut VecDeque<f32>,
    high_ring: &mut VecDeque<f32>,
    active: bool,
) {
    if bass_ring.len() >= AUDIO_WAVE_COLS {
        bass_ring.pop_front();
    }
    bass_ring.push_back(bass);

    if mid_ring.len() >= AUDIO_WAVE_COLS {
        mid_ring.pop_front();
    }
    mid_ring.push_back(mid);

    if high_ring.len() >= AUDIO_WAVE_COLS {
        high_ring.pop_front();
    }
    high_ring.push_back(high);

    let has_sound = bass > 0.008
        || mid > 0.008
        || high > 0.008
        || bass_ring.iter().any(|&v| v > 0.008)
        || mid_ring.iter().any(|&v| v > 0.008)
        || high_ring.iter().any(|&v| v > 0.008);

    if let Ok(mut guard) = shared.lock() {
        guard.bass = bass;
        guard.mid = mid;
        guard.high = high;
        guard.bass_wave = bass_ring.iter().copied().collect();
        guard.mid_wave = mid_ring.iter().copied().collect();
        guard.high_wave = high_ring.iter().copied().collect();
        guard.active = active;
        guard.has_sound = has_sound;
    }
}
