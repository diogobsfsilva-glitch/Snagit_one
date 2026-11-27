//! MP4 (H.264 High + AAC) com a Media Foundation do Windows (VID-01): sem binários externos e com
//! codificação por hardware quando existe. Tempos em unidades de 100 ns, como na Media Foundation.
//!
//! - `Encoder`: fotogramas RGBA com carimbo de tempo (frame rate variável) e PCM 16 bits 48 kHz estéreo.
//! - `Decoder`: lê fotogramas RGBA e PCM, com procura por tempo (cortar, juntar, GIF, miniaturas).
//!
//! Noutros sistemas, os construtores devolvem «ainda não disponível» (AVFoundation fica para o M6).

pub const AUDIO_RATE: u32 = 48_000;
pub const SECOND: i64 = 10_000_000;

#[cfg(windows)]
mod imp {
    use super::{AUDIO_RATE, SECOND};
    use std::path::Path;
    use windows::core::{GUID, HSTRING};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    use windows::Win32::System::Variant::{VT_I8, VT_UI8};

    fn e(err: windows::core::Error) -> String {
        format!("Media Foundation: {}", err.message())
    }

    /// Contagem dos objetos que usam a Media Foundation. Ligar (1.º objeto) e desligar (último) passam
    /// pelo mesmo cadeado: um arranque nunca apanha um encerramento a meio (a corrida que dava
    /// «Shutdown() has been called» com vídeos em paralelo), e a plataforma fica desligada quando não há
    /// objetos (sem isso, a saída do processo podia ficar presa nas rotinas de encerramento dela).
    static MF_REFS: std::sync::Mutex<usize> = std::sync::Mutex::new(0);

    /// Mantém a Media Foundation ligada enquanto existir. Tem de ser o ÚLTIMO campo das estruturas,
    /// para ser largado depois dos objetos COM que dependem dela.
    pub(super) struct MfGuard;

    impl Drop for MfGuard {
        fn drop(&mut self) {
            let mut n = MF_REFS.lock().unwrap_or_else(|p| p.into_inner());
            *n -= 1;
            if *n == 0 {
                unsafe {
                    let _ = MFShutdown();
                }
            }
        }
    }

    /// Prepara a COM nesta thread e liga a Media Foundation (contada; ver `MfGuard`).
    fn startup() -> Result<MfGuard, String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut n = MF_REFS.lock().unwrap_or_else(|p| p.into_inner());
        if *n == 0 {
            unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.map_err(e)?;
        }
        *n += 1;
        Ok(MfGuard)
    }

    fn pack(a: u32, b: u32) -> u64 {
        ((a as u64) << 32) | b as u64
    }

    fn video_type(subtype: &GUID, w: u32, h: u32, fps: u32) -> Result<IMFMediaType, String> {
        unsafe {
            let t = MFCreateMediaType().map_err(e)?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(e)?;
            t.SetGUID(&MF_MT_SUBTYPE, subtype).map_err(e)?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).map_err(e)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, pack(w, h)).map_err(e)?;
            t.SetUINT64(&MF_MT_FRAME_RATE, pack(fps, 1)).map_err(e)?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1)).map_err(e)?;
            Ok(t)
        }
    }

    fn audio_type(subtype: &GUID, avg_bytes: u32) -> Result<IMFMediaType, String> {
        unsafe {
            let t = MFCreateMediaType().map_err(e)?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(e)?;
            t.SetGUID(&MF_MT_SUBTYPE, subtype).map_err(e)?;
            t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(e)?;
            t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_RATE).map_err(e)?;
            t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).map_err(e)?;
            t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, avg_bytes).map_err(e)?;
            t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4).map_err(e)?;
            Ok(t)
        }
    }

    fn sample_from(bytes: &[u8], ts: i64, dur: i64) -> Result<IMFSample, String> {
        unsafe {
            let buf = MFCreateMemoryBuffer(bytes.len() as u32).map_err(e)?;
            let mut p = std::ptr::null_mut();
            buf.Lock(&mut p, None, None).map_err(e)?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            buf.Unlock().map_err(e)?;
            buf.SetCurrentLength(bytes.len() as u32).map_err(e)?;
            let s = MFCreateSample().map_err(e)?;
            s.AddBuffer(&buf).map_err(e)?;
            s.SetSampleTime(ts).map_err(e)?;
            s.SetSampleDuration(dur).map_err(e)?;
            Ok(s)
        }
    }

    pub struct Encoder {
        w: IMFSinkWriter,
        video: u32,
        audio: Option<u32>,
        pub width: u32,
        pub height: u32,
        bgra: Vec<u8>,
        _mf: MfGuard,
    }

    impl Encoder {
        /// `width`/`height` têm de ser pares; `audio` acrescenta uma pista AAC 192 kbps.
        pub fn new(path: &Path, width: u32, height: u32, fps: u32, audio: bool) -> Result<Self, String> {
            if width < 2 || height < 2 || width % 2 != 0 || height % 2 != 0 {
                return Err("dimensões de vídeo inválidas (têm de ser pares)".into());
            }
            let mf = startup()?;
            unsafe {
                let mut attrs = None;
                MFCreateAttributes(&mut attrs, 2).map_err(e)?;
                let attrs = attrs.ok_or("atributos")?;
                attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1).map_err(e)?;
                attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1).map_err(e)?;
                let w = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, &attrs).map_err(e)?;

                // ~0,1 bit por píxel a 30 fps: nítido para texto de ecrã sem ficheiros enormes.
                let bitrate = ((width as u64 * height as u64 * fps as u64) / 8).clamp(1_500_000, 16_000_000) as u32;
                let out = video_type(&MFVideoFormat_H264, width, height, fps)?;
                out.SetUINT32(&MF_MT_AVG_BITRATE, bitrate).map_err(e)?;
                out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32).map_err(e)?;
                let video = w.AddStream(&out).map_err(e)?;
                let inp = video_type(&MFVideoFormat_RGB32, width, height, fps)?;
                inp.SetUINT32(&MF_MT_DEFAULT_STRIDE, width * 4).map_err(e)?; // de cima para baixo
                w.SetInputMediaType(video, &inp, None).map_err(e)?;

                let audio = if audio {
                    let a = w.AddStream(&audio_type(&MFAudioFormat_AAC, 24_000)?).map_err(e)?;
                    w.SetInputMediaType(a, &audio_type(&MFAudioFormat_PCM, AUDIO_RATE * 4)?, None).map_err(e)?;
                    Some(a)
                } else {
                    None // sem fontes de áudio não há pista (VID-01)
                };
                w.BeginWriting().map_err(e)?;
                Ok(Encoder { w, video, audio, width, height, bgra: Vec::new(), _mf: mf })
            }
        }

        /// Fotograma RGBA (`width`×`height`), visível de `ts` até `ts + dur`.
        pub fn write_video(&mut self, rgba: &[u8], ts: i64, dur: i64) -> Result<(), String> {
            if rgba.len() != (self.width * self.height * 4) as usize {
                return Err("fotograma com tamanho errado".into());
            }
            self.bgra.clear();
            self.bgra.extend_from_slice(rgba);
            for px in self.bgra.chunks_exact_mut(4) {
                px.swap(0, 2);
            }
            let s = sample_from(&self.bgra, ts, dur.max(1))?;
            unsafe { self.w.WriteSample(self.video, &s) }.map_err(e)
        }

        /// PCM 16 bits estéreo intercalado, a 48 kHz.
        pub fn write_audio(&mut self, pcm: &[i16], ts: i64) -> Result<(), String> {
            let Some(a) = self.audio else { return Ok(()) };
            if pcm.is_empty() {
                return Ok(());
            }
            let bytes: &[u8] = unsafe { std::slice::from_raw_parts(pcm.as_ptr() as *const u8, pcm.len() * 2) };
            let dur = (pcm.len() / 2) as i64 * SECOND / AUDIO_RATE as i64;
            let s = sample_from(bytes, ts, dur)?;
            unsafe { self.w.WriteSample(a, &s) }.map_err(e)
        }

        pub fn has_audio(&self) -> bool {
            self.audio.is_some()
        }

        pub fn finish(self) -> Result<(), String> {
            unsafe { self.w.Finalize() }.map_err(e)
        }
    }


    pub struct Decoder {
        r: IMFSourceReader,
        pub width: u32,
        pub height: u32,
        /// Tamanho do fotograma devolvido (pode ter margem à direita/em baixo, ex.: 1088 em vez de 1080).
        out_w: u32,
        out_h: u32,
        stride: i32,
        pub duration: i64,
        pub has_audio: bool,
        _mf: MfGuard,
    }

    const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

    impl Decoder {
        pub fn open(path: &Path, want_audio: bool) -> Result<Self, String> {
            let mf = startup()?;
            unsafe {
                let mut attrs = None;
                MFCreateAttributes(&mut attrs, 1).map_err(e)?;
                let attrs = attrs.ok_or("atributos")?;
                attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(e)?;
                let r = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attrs).map_err(e)?;
                r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).map_err(e)?;
                r.SetStreamSelection(VIDEO, true).map_err(e)?;

                // Tamanho visível: abertura mínima do tipo nativo (o H.264 arredonda a múltiplos de 16).
                let native = r.GetNativeMediaType(VIDEO, 0).map_err(e)?;
                let fs = native.GetUINT64(&MF_MT_FRAME_SIZE).map_err(e)?;
                let (mut width, mut height) = ((fs >> 32) as u32, fs as u32);
                let mut area = MFVideoArea::default();
                let blob = std::slice::from_raw_parts_mut(&mut area as *mut _ as *mut u8, std::mem::size_of::<MFVideoArea>());
                if native.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, blob, None).is_ok() && area.Area.cx > 0 && area.Area.cy > 0 {
                    width = area.Area.cx as u32;
                    height = area.Area.cy as u32;
                }

                let t = MFCreateMediaType().map_err(e)?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(e)?;
                t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(e)?;
                r.SetCurrentMediaType(VIDEO, None, &t).map_err(e)?;
                let cur = r.GetCurrentMediaType(VIDEO).map_err(e)?;
                let fs = cur.GetUINT64(&MF_MT_FRAME_SIZE).map_err(e)?;
                let (out_w, out_h) = ((fs >> 32) as u32, fs as u32);
                let stride = cur.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).unwrap_or((out_w * 4) as i32);
                width = width.min(out_w);
                height = height.min(out_h);

                let mut has_audio = false;
                if want_audio && r.SetStreamSelection(AUDIO, true).is_ok() {
                    let a = MFCreateMediaType().map_err(e)?;
                    a.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(e)?;
                    a.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).map_err(e)?;
                    a.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(e)?;
                    a.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_RATE).map_err(e)?;
                    a.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).map_err(e)?;
                    has_audio = r.SetCurrentMediaType(AUDIO, None, &a).is_ok();
                    if !has_audio {
                        let _ = r.SetStreamSelection(AUDIO, false);
                    }
                }
                let pv = r.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION).map_err(e)?;
                let duration = pv.Anonymous.Anonymous.Anonymous.uhVal as i64;
                Ok(Decoder { r, width, height, out_w, out_h, stride, duration, has_audio, _mf: mf })
            }
        }

        /// Vai para o instante `ts` (o próximo fotograma lido é o chave anterior ou o próprio).
        pub fn seek(&mut self, ts: i64) -> Result<(), String> {
            let mut pv = PROPVARIANT::default();
            unsafe {
                let inner = &mut *pv.Anonymous.Anonymous;
                inner.vt = VT_I8;
                inner.Anonymous.hVal = ts.max(0);
                self.r.SetCurrentPosition(&GUID::zeroed(), &pv).map_err(e)
            }
        }

        fn read(&mut self, stream: u32) -> Result<Option<(i64, IMFSample)>, String> {
            loop {
                let (mut flags, mut ts, mut sample) = (0u32, 0i64, None);
                unsafe { self.r.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample)) }.map_err(e)?;
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    return Ok(None);
                }
                if let Some(s) = sample {
                    return Ok(Some((ts, s)));
                }
            }
        }

        /// Próximo fotograma: (instante, RGBA `width`×`height`).
        pub fn next_video(&mut self) -> Result<Option<(i64, Vec<u8>)>, String> {
            let Some((ts, s)) = self.read(VIDEO)? else { return Ok(None) };
            unsafe {
                let buf = s.ConvertToContiguousBuffer().map_err(e)?;
                let row_bytes = self.width as usize * 4;
                let mut out = Vec::with_capacity(row_bytes * self.height as usize);
                let mut push_row = |row: &[u8]| {
                    for px in row.chunks_exact(4) {
                        out.extend_from_slice(&[px[2], px[1], px[0], 255]);
                    }
                };
                // O passo declarado no tipo nem sempre é o do buffer: calculá-lo pelo tamanho real.
                let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
                buf.Lock(&mut p, None, Some(&mut len)).map_err(e)?;
                let data = std::slice::from_raw_parts(p, len as usize);
                // O H.264 descodifica em blocos de 16: o buffer pode ter linhas e colunas a mais
                // (ex.: 336×192 para um vídeo 322×180). Encontrar o número de linhas que divide o buffer.
                let len_us = len as usize;
                let ceil16 = |v: u32| v.div_ceil(16) * 16;
                let pitch = [ceil16(self.out_h), self.out_h, ceil16(self.height), self.height]
                    .iter()
                    .map(|&rows| rows.max(1) as usize)
                    .find(|&rows| len_us % rows == 0 && len_us / rows >= row_bytes && (len_us / rows) % 4 == 0)
                    .map(|rows| len_us / rows)
                    .unwrap_or(len_us / self.out_h.max(1) as usize);
                if std::env::var_os("RECORTE_DEBUG_VIDEO").is_some() {
                    eprintln!("[vídeo] saída {}x{} passo declarado {} buffer {} → passo {}", self.out_w, self.out_h, self.stride, len, pitch);
                }
                for y in 0..self.height as usize {
                    let src_row = if self.stride < 0 { self.out_h as usize - 1 - y } else { y };
                    let start = src_row * pitch;
                    if start + row_bytes <= data.len() {
                        push_row(&data[start..start + row_bytes]);
                    }
                }
                buf.Unlock().map_err(e)?;
                if out.len() != row_bytes * self.height as usize {
                    return Err("fotograma descodificado incompleto".into());
                }
                Ok(Some((ts, out)))
            }
        }

        /// Próximo bloco de áudio: (instante, PCM 16 bits estéreo 48 kHz).
        pub fn next_audio(&mut self) -> Result<Option<(i64, Vec<i16>)>, String> {
            if !self.has_audio {
                return Ok(None);
            }
            let Some((ts, s)) = self.read(AUDIO)? else { return Ok(None) };
            unsafe {
                let buf = s.ConvertToContiguousBuffer().map_err(e)?;
                let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
                buf.Lock(&mut p, None, Some(&mut len)).map_err(e)?;
                let pcm = std::slice::from_raw_parts(p as *const i16, len as usize / 2).to_vec();
                buf.Unlock().map_err(e)?;
                Ok(Some((ts, pcm)))
            }
        }

        /// Seleciona/desseleciona o áudio (para ler só vídeo ou só áudio numa passagem).
        pub fn select(&mut self, video: bool, audio: bool) -> Result<(), String> {
            unsafe {
                self.r.SetStreamSelection(VIDEO, video).map_err(e)?;
                if self.has_audio {
                    self.r.SetStreamSelection(AUDIO, audio).map_err(e)?;
                }
            }
            Ok(())
        }
    }


    #[allow(dead_code)]
    fn _vt_check() -> u16 {
        VT_UI8.0
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::Path;
    const NA: &str = "A gravação e a edição de vídeo ainda não estão disponíveis neste sistema.";

    pub struct Encoder {
        pub width: u32,
        pub height: u32,
    }
    impl Encoder {
        pub fn new(_p: &Path, _w: u32, _h: u32, _fps: u32, _audio: bool) -> Result<Self, String> {
            Err(NA.into())
        }
        pub fn write_video(&mut self, _rgba: &[u8], _ts: i64, _dur: i64) -> Result<(), String> {
            Err(NA.into())
        }
        pub fn write_audio(&mut self, _pcm: &[i16], _ts: i64) -> Result<(), String> {
            Err(NA.into())
        }
        pub fn has_audio(&self) -> bool {
            false
        }
        pub fn finish(self) -> Result<(), String> {
            Err(NA.into())
        }
    }
    pub struct Decoder {
        pub width: u32,
        pub height: u32,
        pub duration: i64,
        pub has_audio: bool,
    }
    impl Decoder {
        pub fn open(_p: &Path, _a: bool) -> Result<Self, String> {
            Err(NA.into())
        }
        pub fn seek(&mut self, _ts: i64) -> Result<(), String> {
            Err(NA.into())
        }
        pub fn next_video(&mut self) -> Result<Option<(i64, Vec<u8>)>, String> {
            Err(NA.into())
        }
        pub fn next_audio(&mut self) -> Result<Option<(i64, Vec<i16>)>, String> {
            Err(NA.into())
        }
        pub fn select(&mut self, _v: bool, _a: bool) -> Result<(), String> {
            Err(NA.into())
        }
    }
}

pub use imp::{Decoder, Encoder};

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn frame(w: u32, h: u32, k: u32) -> Vec<u8> {
        let mut v = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                // fundo cinzento e um quadrado vermelho que anda para a direita
                let inside = x >= k * 8 && x < k * 8 + 40 && y >= 40 && y < 80;
                v[i..i + 4].copy_from_slice(if inside { &[220, 30, 30, 255] } else { &[200, 200, 200, 255] });
            }
        }
        v
    }

    /// Gera o MP4 de amostra do banco de ensaio: `RECORTE_AMOSTRA=<mp4> cargo test -- --ignored gera_amostra`.
    #[test]
    #[ignore]
    fn gera_amostra() {
        let path = std::path::PathBuf::from(std::env::var("RECORTE_AMOSTRA").unwrap());
        let (w, h) = (640, 360);
        let mut enc = Encoder::new(&path, w, h, 30, false).unwrap();
        for k in 0..120u32 {
            let mut f = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                for x in 0..w {
                    let i = ((y * w + x) * 4) as usize;
                    let band = ((x + k * 4) / 80) % 2 == 0;
                    let inside = x >= k * 4 && x < k * 4 + 120 && y >= 120 && y < 240;
                    let c: [u8; 4] = if inside { [16, 122, 110, 255] } else if band { [236, 240, 239, 255] } else { [222, 228, 226, 255] };
                    f[i..i + 4].copy_from_slice(&c);
                }
            }
            enc.write_video(&f, k as i64 * SECOND / 30, SECOND / 30).unwrap();
        }
        enc.finish().unwrap();
    }

    #[test]
    fn ida_e_volta_mp4() {
        let path = std::env::temp_dir().join(format!("recorte-mf-{}.mp4", uuid::Uuid::new_v4()));
        let (w, h) = (322, 180); // largura que não é múltiplo de 16
        let mut enc = Encoder::new(&path, w, h, 30, true).unwrap();
        for k in 0..30u32 {
            enc.write_video(&frame(w, h, k), k as i64 * SECOND / 30, SECOND / 30).unwrap();
        }
        // 1 s de um tom de 440 Hz, em blocos de 20 ms
        let mut n = 0usize;
        while n < AUDIO_RATE as usize {
            let block: Vec<i16> = (n..n + 960).flat_map(|i| {
                let v = ((i as f64 * 440.0 * std::f64::consts::TAU / AUDIO_RATE as f64).sin() * 8000.0) as i16;
                [v, v]
            }).collect();
            enc.write_audio(&block, n as i64 * SECOND / AUDIO_RATE as i64).unwrap();
            n += 960;
        }
        enc.finish().unwrap();

        let mut dec = Decoder::open(&path, true).unwrap();
        assert_eq!((dec.width, dec.height), (w, h));
        assert!((dec.duration - SECOND).abs() < SECOND / 10, "duração {}", dec.duration);
        assert!(dec.has_audio);
        dec.select(true, false).unwrap();
        let mut frames = 0;
        let mut last = Vec::new();
        while let Some((_, f)) = dec.next_video().unwrap() {
            frames += 1;
            last = f;
        }
        assert!(frames >= 29, "fotogramas: {frames}");
        // No último fotograma o quadrado está em x≈232..272: vermelho lá, cinzento à esquerda.
        let px = |x: u32, y: u32| &last[((y * w + x) * 4) as usize..((y * w + x) * 4 + 3) as usize];
        let reds: Vec<(u32, u32)> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).filter(|&(x, y)| { let p = px(x, y); p[0] > 150 && p[1] < 100 }).collect();
        if let (Some(a), Some(b)) = (reds.first(), reds.last()) { eprintln!("vermelho de {a:?} a {b:?} ({} px)", reds.len()); }
        if let Ok(out) = std::env::var("RECORTE_MF_DUMP") { image::RgbaImage::from_raw(w, h, last.clone()).unwrap().save(out).unwrap(); }
        // Posição e área exatas (o H.264 é com perdas, mas um bloco liso volta igual).
        assert!((1500..=1700).contains(&reds.len()), "área vermelha: {}", reds.len());
        assert_eq!((reds.first().unwrap().1, reds.last().unwrap().1), (40, 79));
        let red = px(250, 60);
        assert!(red[0] > 150 && red[1] < 100, "esperava vermelho: {red:?}");
        let grey = px(20, 60);
        assert!(grey[0] > 150 && grey[1] > 150, "esperava cinzento: {grey:?}");

        dec.select(false, true).unwrap();
        dec.seek(0).unwrap();
        let (mut samples, mut peak) = (0usize, 0i16);
        while let Some((_, pcm)) = dec.next_audio().unwrap() {
            samples += pcm.len() / 2;
            peak = peak.max(pcm.iter().map(|s| s.saturating_abs()).max().unwrap_or(0));
        }
        assert!(samples > 40_000, "amostras de áudio: {samples}");
        assert!(peak > 3000, "áudio sem sinal: {peak}");
        drop(dec);
        let _ = std::fs::remove_file(&path);
    }
}
