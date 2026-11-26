//! Fontes de áudio da gravação (VID-02): microfone e áudio do sistema (WASAPI loopback), em modo
//! partilhado. Cada fonte converte para estéreo f32 a 48 kHz e acumula num tampão; o gravador mistura.
//! Nível (RMS) para o medidor do HUD e o aviso de «microfone sem som».

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Mic,
    System,
}

pub struct Source {
    pub kind: Kind,
    pub buffer: Arc<Mutex<VecDeque<f32>>>,
    level: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Source {
    /// Nível recente (RMS, 0–1).
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    /// Retira até `n` amostras estéreo (2·n valores), completando com silêncio.
    /// Se o tampão crescer demais (relógios diferentes), descarta o excesso antigo.
    pub fn take(&self, n: usize, max_backlog: usize) -> Vec<f32> {
        let mut b = self.buffer.lock().unwrap();
        while b.len() > (n + max_backlog) * 2 {
            b.pop_front();
        }
        let k = (n * 2).min(b.len());
        let mut out: Vec<f32> = b.drain(..k).collect();
        out.resize(n * 2, 0.0);
        out
    }

    /// Esvazia o tampão (durante a pausa).
    pub fn clear(&self) {
        self.buffer.lock().unwrap().clear();
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Reamostragem linear simples e mistura de canais para estéreo a 48 kHz.
struct Converter {
    rate: u32,
    pos: f64,
    last: [f32; 2],
}

impl Converter {
    fn push(&mut self, frames: &[[f32; 2]], out: &mut Vec<f32>) {
        if self.rate == crate::mf::AUDIO_RATE {
            for f in frames {
                out.extend_from_slice(f);
            }
            return;
        }
        let step = self.rate as f64 / crate::mf::AUDIO_RATE as f64;
        for f in frames {
            // Interpolar entre a amostra anterior e esta enquanto a posição estiver dentro deste passo.
            while self.pos < 1.0 {
                let t = self.pos as f32;
                out.push(self.last[0] + (f[0] - self.last[0]) * t);
                out.push(self.last[1] + (f[1] - self.last[1]) * t);
                self.pos += step;
            }
            self.pos -= 1.0;
            self.last = *f;
        }
    }
}

#[cfg(windows)]
pub fn start(kind: Kind) -> Result<Source, String> {
    let buffer = Arc::new(Mutex::new(VecDeque::new()));
    let level = Arc::new(AtomicU32::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = std::sync::mpsc::channel();
    let (b2, l2, s2) = (buffer.clone(), level.clone(), stop.clone());
    let thread = std::thread::spawn(move || {
        if let Err(e) = imp::run(kind, &b2, &l2, &s2, &tx) {
            let _ = tx.send(Err(e));
        }
    });
    match rx.recv_timeout(std::time::Duration::from_secs(3)) {
        Ok(Ok(())) => Ok(Source { kind, buffer, level, stop, thread: Some(thread) }),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("a fonte de áudio não respondeu".into()),
    }
}

#[cfg(not(windows))]
pub fn start(_kind: Kind) -> Result<Source, String> {
    Err("A captura de áudio ainda não está disponível neste sistema.".into())
}

#[cfg(windows)]
mod imp {
    use super::{Converter, Kind};
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::Mutex;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};

    fn e(err: windows::core::Error) -> String {
        format!("áudio: {}", err.message())
    }

    pub fn run(
        kind: Kind,
        buffer: &Mutex<VecDeque<f32>>,
        level: &AtomicU32,
        stop: &AtomicBool,
        ready: &std::sync::mpsc::Sender<Result<(), String>>,
    ) -> Result<(), String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(e)?;
            let flow = if kind == Kind::Mic { eCapture } else { eRender };
            let dev = en.GetDefaultAudioEndpoint(flow, eConsole).map_err(|_| {
                if kind == Kind::Mic { "não há microfone ligado".to_string() } else { "não há saída de áudio".to_string() }
            })?;
            let client: IAudioClient = dev.Activate(CLSCTX_ALL, None).map_err(e)?;
            let fmt = client.GetMixFormat().map_err(e)?;
            let wf = std::ptr::read_unaligned(fmt);
            let (channels, rate, bits) = (wf.nChannels as usize, wf.nSamplesPerSec, wf.wBitsPerSample);
            // Formato: float32 (o habitual na mistura do Windows) ou inteiro de 16/32 bits.
            let float = match wf.wFormatTag {
                3 => true,
                0xFFFE => {
                    let ext = std::ptr::read_unaligned(fmt as *const WAVEFORMATEXTENSIBLE);
                    let sub = ext.SubFormat;
                    sub.data1 == 3
                }
                _ => false,
            };
            let flags = if kind == Kind::System { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_000_000, 0, fmt, None).map_err(e)?;
            CoTaskMemFree(Some(fmt as *const _));
            let cap: IAudioCaptureClient = client.GetService().map_err(e)?;
            client.Start().map_err(e)?;
            let _ = ready.send(Ok(()));

            let mut conv = Converter { rate, pos: 0.0, last: [0.0; 2] };
            let mut frames: Vec<[f32; 2]> = Vec::new();
            let mut out: Vec<f32> = Vec::new();
            while !stop.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(10));
                loop {
                    let n = cap.GetNextPacketSize().map_err(e)?;
                    if n == 0 {
                        break;
                    }
                    let (mut data, mut count, mut fl) = (std::ptr::null_mut(), 0u32, 0u32);
                    cap.GetBuffer(&mut data, &mut count, &mut fl, None, None).map_err(e)?;
                    frames.clear();
                    let silent = fl & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                    for i in 0..count as usize {
                        let sample = |c: usize| -> f32 {
                            if silent {
                                return 0.0;
                            }
                            let idx = i * channels + c.min(channels - 1);
                            match (float, bits) {
                                (true, 32) => *(data as *const f32).add(idx),
                                (false, 16) => *(data as *const i16).add(idx) as f32 / 32768.0,
                                (false, 32) => *(data as *const i32).add(idx) as f32 / 2_147_483_648.0,
                                _ => 0.0,
                            }
                        };
                        frames.push([sample(0), sample(1)]);
                    }
                    cap.ReleaseBuffer(count).map_err(e)?;
                    out.clear();
                    conv.push(&frames, &mut out);
                    if !out.is_empty() {
                        let rms = (out.iter().map(|v| v * v).sum::<f32>() / out.len() as f32).sqrt();
                        level.store(rms.to_bits(), Ordering::Relaxed);
                        buffer.lock().unwrap().extend(out.iter().copied());
                    }
                }
            }
            let _ = client.Stop();
            Ok(())
        }
    }
}

/// Mistura as fontes em PCM 16 bits estéreo (soma com limite).
pub fn mix(parts: &[Vec<f32>]) -> Vec<i16> {
    let n = parts.iter().map(|p| p.len()).max().unwrap_or(0);
    (0..n)
        .map(|i| {
            let v: f32 = parts.iter().map(|p| p.get(i).copied().unwrap_or(0.0)).sum();
            (v.clamp(-1.0, 1.0) * 32767.0) as i16
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reamostra_44100_para_48000() {
        let mut c = Converter { rate: 44_100, pos: 0.0, last: [0.0; 2] };
        let frames: Vec<[f32; 2]> = (0..44_100).map(|i| [(i as f32 / 44_100.0), 0.5]).collect();
        let mut out = Vec::new();
        c.push(&frames, &mut out);
        let n = out.len() / 2;
        assert!((47_990..=48_010).contains(&n), "{n}");
        // Rampa preservada: a meio, valor ~0,5.
        assert!((out[n] - 0.5).abs() < 0.01, "{}", out[n]);
    }

    #[test]
    fn mistura_com_limite() {
        let m = mix(&[vec![0.8, -0.8], vec![0.8, -0.1]]);
        assert_eq!(m, vec![32767, -29490]);
    }
}
