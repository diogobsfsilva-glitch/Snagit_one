//! MP4 (H.264 High + AAC) com a Media Foundation do Windows (VID-01): sem binários externos e com
//! codificação por hardware quando existe. Tempos em unidades de 100 ns, como na Media Foundation.
//!
//! - `Encoder`: fotogramas RGBA com carimbo de tempo (frame rate variável) e PCM 16 bits 48 kHz estéreo.
//! - `Decoder`: lê fotogramas RGBA e PCM, com procura por tempo (cortar, juntar, GIF, miniaturas).
//!
//! macOS (M6-B): a mesma API com o AVFoundation — `AVAssetWriter` (H.264 + AAC) e `AVAssetReader`.
//! Noutros sistemas, os construtores devolvem «ainda não disponível».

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

#[cfg(target_os = "macos")]
mod imp {
    use super::{AUDIO_RATE, SECOND};
    use std::ffi::c_void;
    use std::path::Path;
    use std::time::{Duration, Instant};

    use objc2::rc::{autoreleasepool, Retained};
    use objc2::runtime::AnyObject;
    use objc2_av_foundation::{
        AVAssetReader, AVAssetReaderOutput, AVAssetReaderStatus, AVAssetReaderTrackOutput, AVAssetTrack, AVAssetWriter, AVAssetWriterInput,
        AVAssetWriterInputPixelBufferAdaptor, AVAssetWriterStatus, AVFileTypeMPEG4, AVMediaTypeAudio, AVMediaTypeVideo, AVURLAsset,
        AVVideoAverageBitRateKey, AVVideoCodecKey, AVVideoColorPrimariesKey, AVVideoColorPrimaries_ITU_R_709_2,
        AVVideoColorPropertiesKey, AVVideoTransferFunctionKey, AVVideoTransferFunction_ITU_R_709_2, AVVideoYCbCrMatrixKey,
        AVVideoYCbCrMatrix_ITU_R_709_2, AVVideoCodecTypeH264, AVVideoCompressionPropertiesKey, AVVideoHeightKey,
        AVVideoProfileLevelH264HighAutoLevel, AVVideoProfileLevelKey, AVVideoWidthKey,
    };
    use objc2_core_media::{CMSampleBuffer, CMTime, CMTimeRange};
    use objc2_core_video::CVPixelBuffer;
    use objc2_foundation::{NSDictionary, NSError, NSNumber, NSString, NSURL};

    // CoreMedia / CoreVideo: funções C usadas diretamente (ponteiros CF crus, libertados com CFRelease).
    #[repr(C)]
    struct Asbd {
        sample_rate: f64,
        format_id: u32,
        format_flags: u32,
        bytes_per_packet: u32,
        frames_per_packet: u32,
        bytes_per_frame: u32,
        channels_per_frame: u32,
        bits_per_channel: u32,
        reserved: u32,
    }
    #[link(name = "CoreMedia", kind = "framework")]
    #[link(name = "CoreVideo", kind = "framework")]
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: *const c_void);
        fn CMAudioFormatDescriptionCreate(
            alloc: *const c_void, asbd: *const Asbd, layout_size: usize, layout: *const c_void, cookie_size: usize,
            cookie: *const c_void, extensions: *const c_void, out: *mut *const c_void,
        ) -> i32;
        fn CMBlockBufferCreateWithMemoryBlock(
            alloc: *const c_void, block: *mut c_void, block_len: usize, block_alloc: *const c_void, custom: *const c_void,
            offset: usize, data_len: usize, flags: u32, out: *mut *const c_void,
        ) -> i32;
        fn CMBlockBufferReplaceDataBytes(src: *const c_void, dest: *const c_void, offset: usize, len: usize) -> i32;
        fn CMAudioSampleBufferCreateReadyWithPacketDescriptions(
            alloc: *const c_void, data: *const c_void, format: *const c_void, num_samples: isize, pts: CMTime,
            packets: *const c_void, out: *mut *const c_void,
        ) -> i32;
        fn CMSampleBufferGetImageBuffer(sb: *const c_void) -> *const c_void;
        fn CMSampleBufferGetDataBuffer(sb: *const c_void) -> *const c_void;
        fn CMSampleBufferGetPresentationTimeStamp(sb: *const c_void) -> CMTime;
        fn CMBlockBufferGetDataLength(bb: *const c_void) -> usize;
        fn CMBlockBufferCopyDataBytes(bb: *const c_void, offset: usize, len: usize, dest: *mut c_void) -> i32;
        fn CVPixelBufferPoolCreatePixelBuffer(alloc: *const c_void, pool: *const c_void, out: *mut *const c_void) -> i32;
        fn CVPixelBufferLockBaseAddress(pb: *const c_void, flags: u64) -> i32;
        fn CVPixelBufferUnlockBaseAddress(pb: *const c_void, flags: u64) -> i32;
        fn CVPixelBufferGetBaseAddress(pb: *const c_void) -> *mut u8;
        fn CVPixelBufferGetBytesPerRow(pb: *const c_void) -> usize;
        fn CVPixelBufferGetWidth(pb: *const c_void) -> usize;
        fn CVPixelBufferGetHeight(pb: *const c_void) -> usize;
    }

    const BGRA: u32 = 0x4247_5241; // kCVPixelFormatType_32BGRA
    const LPCM: u32 = 0x6C70_636D; // kAudioFormatLinearPCM
    const AAC: u32 = 0x6161_6320; // kAudioFormatMPEG4AAC
    const READ_ONLY: u64 = 1; // kCVPixelBufferLock_ReadOnly
    /// CMTime em unidades de 100 ns, como na Media Foundation.
    const SCALE: i32 = SECOND as i32;

    fn cm(t: i64) -> CMTime {
        unsafe { CMTime::new(t, SCALE) }
    }
    fn from_cm(t: CMTime) -> i64 {
        if t.timescale == 0 { 0 } else { (t.value as i128 * SECOND as i128 / t.timescale as i128) as i64 }
    }
    fn ns(e: Retained<NSError>) -> String {
        format!("AVFoundation: {}", e.localizedDescription())
    }
    fn key(k: Option<&'static NSString>) -> Result<&'static NSString, String> {
        k.ok_or_else(|| "AVFoundation: constante em falta".into())
    }
    fn s(v: &str) -> Retained<NSString> {
        NSString::from_str(v)
    }
    fn dict(pairs: &[(&NSString, &AnyObject)]) -> Retained<NSDictionary<NSString, AnyObject>> {
        let (k, v): (Vec<&NSString>, Vec<&AnyObject>) = pairs.iter().copied().unzip();
        NSDictionary::from_slices(&k, &v)
    }
    fn url(path: &Path) -> Result<Retained<NSURL>, String> {
        Ok(NSURL::fileURLWithPath(&s(path.to_str().ok_or("caminho inválido")?)))
    }
    fn cf<T>(r: &T) -> *const c_void {
        r as *const T as *const c_void
    }

    pub struct Encoder {
        pub width: u32,
        pub height: u32,
        writer: Retained<AVAssetWriter>,
        video: Retained<AVAssetWriterInput>,
        adaptor: Retained<AVAssetWriterInputPixelBufferAdaptor>,
        audio: Option<Retained<AVAssetWriterInput>>,
        audio_fmt: *const c_void,
        /// Fim do último fotograma ou bloco de áudio (duração do ficheiro).
        end: i64,
    }

    // O AVAssetWriter pode ser usado noutra thread, desde que uma de cada vez (o `&mut self` garante-o).
    unsafe impl Send for Encoder {}

    impl Encoder {
        pub fn new(path: &Path, width: u32, height: u32, fps: u32, audio: bool) -> Result<Self, String> {
            let _ = std::fs::remove_file(path); // o AVAssetWriter não substitui ficheiros
            unsafe {
                let writer = AVAssetWriter::assetWriterWithURL_fileType_error(&*url(path)?, key(AVFileTypeMPEG4)?).map_err(ns)?;
                // ~0,1 bit por píxel a 30 fps, como no Windows.
                let bitrate = ((width as u64 * height as u64 * fps as u64) / 8).clamp(1_500_000, 16_000_000);
                let compression = dict(&[
                    (key(AVVideoAverageBitRateKey)?, &NSNumber::new_u64(bitrate)),
                    (key(AVVideoProfileLevelKey)?, key(AVVideoProfileLevelH264HighAutoLevel)?),
                ]);
                let (w, h) = (NSNumber::new_u32(width), NSNumber::new_u32(height));
                // BT.709 explícito: sem marcação, a conversão para YUV e a de volta usam matrizes diferentes
                // e as cores saturadas desviam-se (vermelho 220,30,30 voltava 201,10,31).
                let color = dict(&[
                    (key(AVVideoColorPrimariesKey)?, key(AVVideoColorPrimaries_ITU_R_709_2)?),
                    (key(AVVideoTransferFunctionKey)?, key(AVVideoTransferFunction_ITU_R_709_2)?),
                    (key(AVVideoYCbCrMatrixKey)?, key(AVVideoYCbCrMatrix_ITU_R_709_2)?),
                ]);
                let settings = dict(&[
                    (key(AVVideoColorPropertiesKey)?, &color),
                    (key(AVVideoCodecKey)?, key(AVVideoCodecTypeH264)?),
                    (key(AVVideoWidthKey)?, &w),
                    (key(AVVideoHeightKey)?, &h),
                    (key(AVVideoCompressionPropertiesKey)?, &compression),
                ]);
                let video = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(key(AVMediaTypeVideo)?, Some(&settings));
                video.setExpectsMediaDataInRealTime(true);
                let attrs = dict(&[(&s("PixelFormatType"), &NSNumber::new_u32(BGRA)), (&s("Width"), &w), (&s("Height"), &h)]);
                let adaptor = AVAssetWriterInputPixelBufferAdaptor::assetWriterInputPixelBufferAdaptorWithAssetWriterInput_sourcePixelBufferAttributes(&video, Some(&attrs));
                if !writer.canAddInput(&video) {
                    return Err("AVFoundation: entrada de vídeo recusada".into());
                }
                writer.addInput(&video);

                let (mut audio_in, mut audio_fmt) = (None, std::ptr::null());
                if audio {
                    let a = dict(&[
                        (&s("AVFormatIDKey"), &NSNumber::new_u32(AAC)),
                        (&s("AVSampleRateKey"), &NSNumber::new_u32(AUDIO_RATE)),
                        (&s("AVNumberOfChannelsKey"), &NSNumber::new_u32(2)),
                        (&s("AVEncoderBitRateKey"), &NSNumber::new_u32(160_000)),
                    ]);
                    let input = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(key(AVMediaTypeAudio)?, Some(&a));
                    input.setExpectsMediaDataInRealTime(true);
                    if writer.canAddInput(&input) {
                        writer.addInput(&input);
                        let asbd = Asbd {
                            sample_rate: AUDIO_RATE as f64,
                            format_id: LPCM,
                            format_flags: 0x4 | 0x8, // inteiro com sinal, compacto
                            bytes_per_packet: 4,
                            frames_per_packet: 1,
                            bytes_per_frame: 4,
                            channels_per_frame: 2,
                            bits_per_channel: 16,
                            reserved: 0,
                        };
                        let null = std::ptr::null();
                        if CMAudioFormatDescriptionCreate(null, &asbd, 0, null, 0, null, null, &mut audio_fmt) != 0 {
                            return Err("CoreMedia: formato de áudio".into());
                        }
                        audio_in = Some(input);
                    }
                }
                if !writer.startWriting() {
                    return Err(writer.error().map(ns).unwrap_or_else(|| "AVFoundation: startWriting".into()));
                }
                writer.startSessionAtSourceTime(cm(0));
                Ok(Encoder { width, height, writer, video, adaptor, audio: audio_in, audio_fmt, end: 0 })
            }
        }

        /// Espera que a entrada aceite mais dados (até 3 s).
        fn ready(&self, input: &AVAssetWriterInput) -> Result<(), String> {
            let t = Instant::now();
            unsafe {
                while !input.isReadyForMoreMediaData() {
                    if self.writer.status() == AVAssetWriterStatus::Failed {
                        return Err(self.writer.error().map(ns).unwrap_or_else(|| "AVFoundation: falha".into()));
                    }
                    if t.elapsed() > Duration::from_secs(3) {
                        return Err("AVFoundation: o codificador deixou de aceitar dados".into());
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            Ok(())
        }

        /// Fotograma RGBA (`width`×`height`), visível de `ts` até `ts + dur`.
        pub fn write_video(&mut self, rgba: &[u8], ts: i64, dur: i64) -> Result<(), String> {
            if rgba.len() != (self.width * self.height * 4) as usize {
                return Err("fotograma com tamanho errado".into());
            }
            self.ready(&self.video)?;
            autoreleasepool(|_| unsafe {
                let pool = self.adaptor.pixelBufferPool().ok_or("AVFoundation: sem pixelBufferPool")?;
                let mut pb = std::ptr::null();
                if CVPixelBufferPoolCreatePixelBuffer(std::ptr::null(), cf(&*pool), &mut pb) != 0 || pb.is_null() {
                    return Err("CoreVideo: sem memória para o fotograma".to_string());
                }
                CVPixelBufferLockBaseAddress(pb, 0);
                let (base, stride) = (CVPixelBufferGetBaseAddress(pb), CVPixelBufferGetBytesPerRow(pb));
                let row = self.width as usize * 4;
                for y in 0..self.height as usize {
                    let dst = std::slice::from_raw_parts_mut(base.add(y * stride), row);
                    for (d, p) in dst.chunks_exact_mut(4).zip(rgba[y * row..(y + 1) * row].chunks_exact(4)) {
                        d.copy_from_slice(&[p[2], p[1], p[0], 255]);
                    }
                }
                CVPixelBufferUnlockBaseAddress(pb, 0);
                let ok = self.adaptor.appendPixelBuffer_withPresentationTime(&*(pb as *const CVPixelBuffer), cm(ts));
                CFRelease(pb);
                if !ok {
                    return Err(self.writer.error().map(ns).unwrap_or_else(|| "AVFoundation: fotograma recusado".into()));
                }
                Ok(())
            })?;
            self.end = self.end.max(ts + dur.max(1));
            Ok(())
        }

        /// PCM 16 bits estéreo intercalado, a 48 kHz.
        pub fn write_audio(&mut self, pcm: &[i16], ts: i64) -> Result<(), String> {
            let Some(input) = &self.audio else { return Ok(()) };
            let frames = pcm.len() / 2;
            if frames == 0 {
                return Ok(());
            }
            self.ready(input)?;
            let len = frames * 4;
            autoreleasepool(|_| unsafe {
                let null = std::ptr::null();
                let (mut bb, mut sb) = (null, null);
                // kCMBlockBufferAssureMemoryNowFlag = 1
                if CMBlockBufferCreateWithMemoryBlock(null, std::ptr::null_mut(), len, null, null, 0, len, 1, &mut bb) != 0 {
                    return Err("CoreMedia: bloco de áudio".to_string());
                }
                CMBlockBufferReplaceDataBytes(pcm.as_ptr() as *const c_void, bb, 0, len);
                let r = CMAudioSampleBufferCreateReadyWithPacketDescriptions(null, bb, self.audio_fmt, frames as isize, cm(ts), null, &mut sb);
                CFRelease(bb);
                if r != 0 || sb.is_null() {
                    return Err("CoreMedia: amostra de áudio".into());
                }
                let ok = input.appendSampleBuffer(&*(sb as *const CMSampleBuffer));
                CFRelease(sb);
                if !ok {
                    return Err(self.writer.error().map(ns).unwrap_or_else(|| "AVFoundation: áudio recusado".into()));
                }
                Ok(())
            })?;
            self.end = self.end.max(ts + frames as i64 * SECOND / AUDIO_RATE as i64);
            Ok(())
        }

        pub fn has_audio(&self) -> bool {
            self.audio.is_some()
        }

        pub fn finish(self) -> Result<(), String> {
            unsafe {
                self.video.markAsFinished();
                if let Some(a) = &self.audio {
                    a.markAsFinished();
                }
                self.writer.endSessionAtSourceTime(cm(self.end));
                #[allow(deprecated)]
                let ok = self.writer.finishWriting();
                if !ok || self.writer.status() != AVAssetWriterStatus::Completed {
                    return Err(self.writer.error().map(ns).unwrap_or_else(|| "AVFoundation: finishWriting".into()));
                }
            }
            Ok(())
        }
    }

    impl Drop for Encoder {
        fn drop(&mut self) {
            if !self.audio_fmt.is_null() {
                unsafe { CFRelease(self.audio_fmt) };
            }
        }
    }

    /// Leitor de uma pista a partir de um instante (o AVAssetReader não procura: recria-se).
    struct Reader {
        reader: Retained<AVAssetReader>,
        output: Retained<AVAssetReaderTrackOutput>,
    }

    impl Reader {
        fn new(asset: &AVURLAsset, track: &AVAssetTrack, settings: &NSDictionary<NSString, AnyObject>, from: i64, duration: i64) -> Result<Self, String> {
            unsafe {
                let reader = AVAssetReader::assetReaderWithAsset_error(asset).map_err(ns)?;
                let output = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(track, Some(settings));
                output.setAlwaysCopiesSampleData(false);
                reader.addOutput(&output);
                if from > 0 {
                    reader.setTimeRange(CMTimeRange { start: cm(from), duration: cm((duration - from).max(0) + SECOND) });
                }
                if !reader.startReading() {
                    return Err(reader.error().map(ns).unwrap_or_else(|| "AVFoundation: startReading".into()));
                }
                Ok(Reader { reader, output })
            }
        }

        /// Próxima amostra (`None` no fim da pista).
        fn next(&self) -> Result<Option<Retained<CMSampleBuffer>>, String> {
            unsafe {
                match self.output.copyNextSampleBuffer() {
                    Some(sb) => Ok(Some(sb)),
                    None if self.reader.status() == AVAssetReaderStatus::Failed => {
                        Err(self.reader.error().map(ns).unwrap_or_else(|| "AVFoundation: leitura".into()))
                    }
                    None => Ok(None),
                }
            }
        }
    }

    impl Drop for Reader {
        fn drop(&mut self) {
            unsafe { self.reader.cancelReading() };
        }
    }

    pub struct Decoder {
        pub width: u32,
        pub height: u32,
        pub duration: i64,
        pub has_audio: bool,
        asset: Retained<AVURLAsset>,
        vtrack: Retained<AVAssetTrack>,
        atrack: Option<Retained<AVAssetTrack>>,
        pos: i64,
        video_on: bool,
        audio_on: bool,
        vr: Option<Reader>,
        ar: Option<Reader>,
    }

    unsafe impl Send for Decoder {}

    impl Decoder {
        pub fn open(path: &Path, want_audio: bool) -> Result<Self, String> {
            if !path.exists() {
                return Err(format!("ficheiro não encontrado: {}", path.display()));
            }
            unsafe {
                let asset = AVURLAsset::URLAssetWithURL_options(&*url(path)?, None);
                #[allow(deprecated)]
                let vtrack = asset.tracksWithMediaType(key(AVMediaTypeVideo)?).firstObject().ok_or("o ficheiro não tem vídeo")?;
                let size = vtrack.naturalSize();
                #[allow(deprecated)]
                let duration = from_cm(asset.duration());
                #[allow(deprecated)]
                let atrack = if want_audio { asset.tracksWithMediaType(key(AVMediaTypeAudio)?).firstObject() } else { None };
                Ok(Decoder {
                    width: size.width.round() as u32,
                    height: size.height.round() as u32,
                    duration,
                    has_audio: atrack.is_some(),
                    asset,
                    vtrack,
                    atrack,
                    pos: 0,
                    video_on: true,
                    audio_on: true,
                    vr: None,
                    ar: None,
                })
            }
        }

        /// Vai para o instante `ts` (o próximo fotograma lido é o chave anterior ou o próprio).
        pub fn seek(&mut self, ts: i64) -> Result<(), String> {
            self.pos = ts.max(0);
            self.vr = None;
            self.ar = None;
            Ok(())
        }

        /// Próximo fotograma: (instante, RGBA `width`×`height`).
        pub fn next_video(&mut self) -> Result<Option<(i64, Vec<u8>)>, String> {
            if !self.video_on {
                return Ok(None);
            }
            if self.vr.is_none() {
                let settings = dict(&[(&s("PixelFormatType"), &NSNumber::new_u32(BGRA))]);
                self.vr = Some(Reader::new(&self.asset, &self.vtrack, &settings, self.pos, self.duration)?);
            }
            let reader = self.vr.as_ref().expect("leitor de vídeo");
            let (w, h) = (self.width as usize, self.height as usize);
            autoreleasepool(|_| unsafe {
                let Some(sb) = reader.next()? else { return Ok(None) };
                let sbp = cf(&*sb);
                let ts = from_cm(CMSampleBufferGetPresentationTimeStamp(sbp));
                let pb = CMSampleBufferGetImageBuffer(sbp);
                if pb.is_null() {
                    return Err("fotograma sem imagem".to_string());
                }
                CVPixelBufferLockBaseAddress(pb, READ_ONLY);
                let (base, stride) = (CVPixelBufferGetBaseAddress(pb), CVPixelBufferGetBytesPerRow(pb));
                let (pw, ph) = (CVPixelBufferGetWidth(pb), CVPixelBufferGetHeight(pb));
                let mut out = vec![0u8; w * h * 4];
                for y in 0..h.min(ph) {
                    let src = std::slice::from_raw_parts(base.add(y * stride), w.min(pw) * 4);
                    for (d, p) in out[y * w * 4..].chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                        d.copy_from_slice(&[p[2], p[1], p[0], 255]);
                    }
                }
                CVPixelBufferUnlockBaseAddress(pb, READ_ONLY);
                Ok(Some((ts, out)))
            })
        }

        /// Próximo bloco de áudio: (instante, PCM 16 bits estéreo 48 kHz).
        pub fn next_audio(&mut self) -> Result<Option<(i64, Vec<i16>)>, String> {
            let Some(track) = self.atrack.as_ref().filter(|_| self.audio_on) else { return Ok(None) };
            if self.ar.is_none() {
                let no = NSNumber::new_bool(false);
                let settings = dict(&[
                    (&s("AVFormatIDKey"), &NSNumber::new_u32(LPCM)),
                    (&s("AVSampleRateKey"), &NSNumber::new_u32(AUDIO_RATE)),
                    (&s("AVNumberOfChannelsKey"), &NSNumber::new_u32(2)),
                    (&s("AVLinearPCMBitDepthKey"), &NSNumber::new_u32(16)),
                    (&s("AVLinearPCMIsFloatKey"), &no),
                    (&s("AVLinearPCMIsBigEndianKey"), &no),
                    (&s("AVLinearPCMIsNonInterleaved"), &no),
                ]);
                self.ar = Some(Reader::new(&self.asset, track, &settings, self.pos, self.duration)?);
            }
            let reader = self.ar.as_ref().expect("leitor de áudio");
            autoreleasepool(|_| unsafe {
                let Some(sb) = reader.next()? else { return Ok(None) };
                let sbp = cf(&*sb);
                let ts = from_cm(CMSampleBufferGetPresentationTimeStamp(sbp));
                let bb = CMSampleBufferGetDataBuffer(sbp);
                if bb.is_null() {
                    return Ok(Some((ts, Vec::new())));
                }
                let len = CMBlockBufferGetDataLength(bb);
                let mut pcm = vec![0i16; len / 2];
                CMBlockBufferCopyDataBytes(bb, 0, pcm.len() * 2, pcm.as_mut_ptr() as *mut c_void);
                Ok(Some((ts, pcm)))
            })
        }

        /// Seleciona/desseleciona as pistas (cada uma tem o seu leitor).
        pub fn select(&mut self, video: bool, audio: bool) -> Result<(), String> {
            self.video_on = video;
            self.audio_on = audio;
            if !video {
                self.vr = None;
            }
            if !audio {
                self.ar = None;
            }
            Ok(())
        }
    }

    #[allow(dead_code)]
    fn _output_is_reader_output(o: &AVAssetReaderTrackOutput) -> &AVAssetReaderOutput {
        o
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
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

#[cfg(all(test, any(windows, target_os = "macos")))]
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
        // Posição e área (o H.264 é com perdas: um bloco liso volta igual, mas a borda pode perder uma
        // linha — o descodificador do macOS suaviza a borda junto ao limite do macrobloco).
        assert!((1500..=1700).contains(&reds.len()), "área vermelha: {}", reds.len());
        let (top, bottom) = (reds.first().unwrap().1, reds.last().unwrap().1);
        assert!((40..=41).contains(&top) && (78..=79).contains(&bottom), "linhas vermelhas {top}..{bottom}");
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
