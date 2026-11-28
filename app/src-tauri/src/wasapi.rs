//! Fontes de áudio da gravação (VID-02): microfone e áudio do sistema. Windows: WASAPI (loopback), em
//! modo partilhado. macOS: um `SCStream` do ScreenCaptureKit por fonte — `capturesAudio` (sem o som desta
//! app) ou `captureMicrophone` (macOS 15+). Cada fonte converte para estéreo f32 a 48 kHz e acumula num tampão; o gravador mistura.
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

#[cfg(any(windows, target_os = "macos"))]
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

#[cfg(all(not(windows), not(target_os = "macos")))]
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

/// Formato de uma amostra de áudio do CoreMedia (`AudioStreamBasicDescription`).
#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Asbd {
    pub sample_rate: f64,
    pub format_id: u32,
    pub format_flags: u32,
    pub bytes_per_packet: u32,
    pub frames_per_packet: u32,
    pub bytes_per_frame: u32,
    pub channels_per_frame: u32,
    pub bits_per_channel: u32,
    pub reserved: u32,
}

/// PCM do CoreMedia (float ou inteiro, intercalado ou em planos) → fotogramas estéreo f32.
/// Mono passa para os dois canais; com mais de dois canais ficam os dois primeiros.
#[cfg(target_os = "macos")]
pub(crate) fn decode(a: &Asbd, data: &[u8], frames: usize) -> Vec<[f32; 2]> {
    const FLOAT: u32 = 1;
    const NON_INTERLEAVED: u32 = 1 << 5;
    let ch = a.channels_per_frame.max(1) as usize;
    let bytes = (a.bits_per_channel / 8).max(1) as usize;
    let float = a.format_flags & FLOAT != 0;
    let planar = a.format_flags & NON_INTERLEAVED != 0;
    let frames = frames.min(data.len() / (ch * bytes));
    let at = |i: usize, c: usize| -> f32 {
        let c = c.min(ch - 1);
        let idx = if planar { c * frames + i } else { i * ch + c };
        let b = &data[idx * bytes..idx * bytes + bytes];
        match (float, bytes) {
            (true, 4) => f32::from_ne_bytes([b[0], b[1], b[2], b[3]]),
            (false, 2) => i16::from_ne_bytes([b[0], b[1]]) as f32 / 32768.0,
            (false, 4) => i32::from_ne_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0,
            _ => 0.0,
        }
    };
    (0..frames).map(|i| [at(i, 0), at(i, 1)]).collect()
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{decode, Asbd, Converter, Kind};
    use std::collections::VecDeque;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::Duration;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, sel, AllocAnyThread, DefinedClass};
    use objc2_core_media::{CMSampleBuffer, CMTime};
    use objc2_foundation::{NSArray, NSError, NSObject};
    use objc2_screen_capture_kit::{SCContentFilter, SCStream, SCStreamConfiguration, SCStreamOutput, SCStreamOutputType};

    #[link(name = "CoreMedia", kind = "framework")]
    extern "C" {
        fn CMSampleBufferGetFormatDescription(sb: *const c_void) -> *const c_void;
        fn CMAudioFormatDescriptionGetStreamBasicDescription(desc: *const c_void) -> *const Asbd;
        fn CMSampleBufferGetNumSamples(sb: *const c_void) -> isize;
        fn CMSampleBufferGetDataBuffer(sb: *const c_void) -> *const c_void;
        fn CMBlockBufferGetDataLength(bb: *const c_void) -> usize;
        fn CMBlockBufferCopyDataBytes(bb: *const c_void, offset: usize, len: usize, dest: *mut c_void) -> i32;
    }

    pub struct Sink {
        want: SCStreamOutputType,
        conv: Mutex<Option<Converter>>,
        buffer: Arc<Mutex<VecDeque<f32>>>,
        level: Arc<AtomicU32>,
    }

    impl Sink {
        fn push(&self, sb: &CMSampleBuffer) {
            let p = sb as *const CMSampleBuffer as *const c_void;
            let (asbd, data, frames) = unsafe {
                let desc = CMSampleBufferGetFormatDescription(p);
                let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(desc);
                let bb = CMSampleBufferGetDataBuffer(p);
                if asbd.is_null() || bb.is_null() {
                    return;
                }
                let mut data = vec![0u8; CMBlockBufferGetDataLength(bb)];
                CMBlockBufferCopyDataBytes(bb, 0, data.len(), data.as_mut_ptr() as *mut c_void);
                (*asbd, data, CMSampleBufferGetNumSamples(p).max(0) as usize)
            };
            let frames = decode(&asbd, &data, frames);
            let mut out = Vec::with_capacity(frames.len() * 2);
            {
                let mut conv = self.conv.lock().unwrap();
                let c = conv.get_or_insert_with(|| Converter { rate: asbd.sample_rate.round() as u32, pos: 0.0, last: [0.0; 2] });
                c.push(&frames, &mut out);
            }
            if !out.is_empty() {
                let rms = (out.iter().map(|v| v * v).sum::<f32>() / out.len() as f32).sqrt();
                self.level.store(rms.to_bits(), Ordering::Relaxed);
                self.buffer.lock().unwrap().extend(out);
            }
        }
    }

    define_class!(
        // Recebe as amostras do SCStream (numa fila própria) e passa-as para o tampão da fonte.
        #[unsafe(super(NSObject))]
        #[name = "RecorteAudioSink"]
        #[ivars = Sink]
        struct AudioSink;

        unsafe impl NSObjectProtocol for AudioSink {}

        unsafe impl SCStreamOutput for AudioSink {
            #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
            unsafe fn did_output(&self, _stream: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
                if kind == self.ivars().want {
                    self.ivars().push(sample);
                }
            }
        }
    );

    impl AudioSink {
        fn new(sink: Sink) -> Retained<Self> {
            let this = Self::alloc().set_ivars(sink);
            unsafe { msg_send![super(this), init] }
        }
    }

    fn ns(e: Retained<NSError>) -> String {
        format!("áudio: {}", e.localizedDescription())
    }

    /// Arranca ou para o `SCStream` e espera pela resposta.
    fn control(stream: &SCStream, start: bool) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        let block = RcBlock::new(move |e: *mut NSError| {
            let _ = tx.send(unsafe { e.as_ref() }.map(|e| e.localizedDescription().to_string()));
        });
        unsafe {
            if start {
                stream.startCaptureWithCompletionHandler(Some(&block));
            } else {
                stream.stopCaptureWithCompletionHandler(Some(&block));
            }
        }
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(None) => Ok(()),
            Ok(Some(e)) => Err(format!("áudio: {e}")),
            Err(_) => Err("a fonte de áudio não respondeu".into()),
        }
    }

    pub fn run(
        kind: Kind,
        buffer: &Arc<Mutex<VecDeque<f32>>>,
        level: &Arc<AtomicU32>,
        stop: &AtomicBool,
        ready: &mpsc::Sender<Result<(), String>>,
    ) -> Result<(), String> {
        let content = crate::sck::shareable_content()?;
        let display = unsafe { content.displays() }.firstObject().ok_or("não há nenhum ecrã")?;
        unsafe {
            let filter = SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), &display, &NSArray::new());
            let config = SCStreamConfiguration::new();
            // O vídeo do SCStream não é usado: o mínimo possível.
            config.setWidth(2);
            config.setHeight(2);
            config.setMinimumFrameInterval(CMTime::new(1, 1));
            config.setShowsCursor(false);
            let want = match kind {
                Kind::System => {
                    config.setCapturesAudio(true);
                    config.setSampleRate(crate::mf::AUDIO_RATE as isize);
                    config.setChannelCount(2);
                    config.setExcludesCurrentProcessAudio(true);
                    SCStreamOutputType::Audio
                }
                Kind::Mic => {
                    // ponytail: o microfone pelo ScreenCaptureKit só existe no macOS 15+; no 14 a gravação
                    // segue sem microfone (com aviso). Para o 14, o AVAudioEngine.
                    if !config.respondsToSelector(sel!(setCaptureMicrophone:)) {
                        return Err("o microfone na gravação precisa do macOS 15 ou posterior".into());
                    }
                    config.setCaptureMicrophone(true);
                    SCStreamOutputType::Microphone
                }
            };
            let sink = AudioSink::new(Sink { want, conv: Mutex::new(None), buffer: buffer.clone(), level: level.clone() });
            let stream = SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &filter, &config, None);
            let queue = dispatch2::DispatchQueue::new("recorte.audio", None);
            let out = ProtocolObject::from_ref(&*sink);
            // O ecrã também tem de ter destino (senão o SCStream regista um aviso por fotograma); é ignorado.
            stream.addStreamOutput_type_sampleHandlerQueue_error(out, SCStreamOutputType::Screen, Some(&queue)).map_err(ns)?;
            stream.addStreamOutput_type_sampleHandlerQueue_error(out, want, Some(&queue)).map_err(ns)?;
            control(&stream, true)?;
            let _ = ready.send(Ok(()));
            while !stop.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = control(&stream, false);
        }
        Ok(())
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

    #[cfg(target_os = "macos")]
    #[test]
    fn descodifica_pcm_do_coremedia() {
        // Float em planos (o formato do ScreenCaptureKit): canal esquerdo e depois o direito.
        let a = Asbd { sample_rate: 48_000.0, format_id: 0, format_flags: 1 | 1 << 5, bytes_per_packet: 4, frames_per_packet: 1, bytes_per_frame: 4, channels_per_frame: 2, bits_per_channel: 32, reserved: 0 };
        let data: Vec<u8> = [0.5f32, 0.25, -0.5, -0.25].iter().flat_map(|v| v.to_ne_bytes()).collect();
        assert_eq!(decode(&a, &data, 2), vec![[0.5, -0.5], [0.25, -0.25]]);
        // Inteiro de 16 bits mono intercalado: o mesmo valor nos dois canais.
        let m = Asbd { format_flags: 0, channels_per_frame: 1, bits_per_channel: 16, bytes_per_packet: 2, bytes_per_frame: 2, ..a };
        let data: Vec<u8> = [16384i16, -16384].iter().flat_map(|v| v.to_ne_bytes()).collect();
        assert_eq!(decode(&m, &data, 2), vec![[0.5, 0.5], [-0.5, -0.5]]);
        // Dados a menos do que os fotogramas anunciados: não lê para lá do fim.
        assert_eq!(decode(&m, &data, 10).len(), 2);
    }

    #[test]
    fn mistura_com_limite() {
        let m = mix(&[vec![0.8, -0.8], vec![0.8, -0.1]]);
        assert_eq!(m, vec![32767, -29490]);
    }
}
