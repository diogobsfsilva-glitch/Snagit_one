//! Efeitos da gravação (v2 M5): realce do cursor e anéis de clique desenhados nos fotogramas
//! (VID-05), e redução de ruído clássica do microfone (VID-07, sem modelos de IA).

// ---------------------------------------------------------------------------------------------
// Cursor e cliques
// ---------------------------------------------------------------------------------------------

/// Pinta um disco (ou um anel, se `inner > 0`) com cor RGBA e anti-serrilhado na borda.
pub fn disc(frame: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, radius: f32, inner: f32, color: [u8; 4]) {
    let (x0, x1) = (((cx - radius - 1.0).floor().max(0.0)) as u32, ((cx + radius + 1.0).ceil().min(w as f32)) as u32);
    let (y0, y1) = (((cy - radius - 1.0).floor().max(0.0)) as u32, ((cy + radius + 1.0).ceil().min(h as f32)) as u32);
    for y in y0..y1 {
        for x in x0..x1 {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let outer = (radius - d + 0.5).clamp(0.0, 1.0);
            let hole = if inner > 0.0 { (inner - d + 0.5).clamp(0.0, 1.0) } else { 0.0 };
            let cov = (outer - hole).max(0.0) * color[3] as f32 / 255.0;
            if cov <= 0.0 {
                continue;
            }
            let i = ((y * w + x) * 4) as usize;
            for k in 0..3 {
                frame[i + k] = (frame[i + k] as f32 * (1.0 - cov) + color[k] as f32 * cov).round() as u8;
            }
        }
    }
}

/// Realce do cursor: um disco amarelo translúcido por baixo do ponteiro.
pub fn highlight(frame: &mut [u8], w: u32, h: u32, x: f32, y: f32) {
    disc(frame, w, h, x, y, 26.0, 0.0, [255, 214, 10, 90]);
}

/// Duração da animação de um clique.
pub const CLICK_MS: u64 = 450;

/// Anel de clique: cresce e desvanece ao longo de `CLICK_MS` (`t` em ms desde o clique).
pub fn click_ring(frame: &mut [u8], w: u32, h: u32, x: f32, y: f32, t_ms: u64) {
    if t_ms >= CLICK_MS {
        return;
    }
    let p = t_ms as f32 / CLICK_MS as f32;
    let r = 10.0 + 26.0 * p;
    let alpha = (230.0 * (1.0 - p)) as u8;
    disc(frame, w, h, x, y, r, r - 4.0, [229, 72, 77, alpha]);
}

/// Estado do botão esquerdo (Windows e macOS). Noutros sistemas: nunca premido.
pub fn left_down() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0
    }
    #[cfg(target_os = "macos")]
    {
        #[link(name = "CoreGraphics", kind = "framework")]
        extern "C" {
            fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
        }
        // kCGEventSourceStateCombinedSessionState = 0, kCGMouseButtonLeft = 0
        unsafe { CGEventSourceButtonState(0, 0) }
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    false
}

// ---------------------------------------------------------------------------------------------
// Redução de ruído (subtração espectral)
// ---------------------------------------------------------------------------------------------

const N: usize = 1024; // ~21 ms a 48 kHz
const HOP: usize = N / 2;
/// Atraso total do redutor (amostras).
#[allow(dead_code)] // usado nos testes e documentado como parte da API
pub const DELAY: usize = N;

/// FFT complexa radix-2, no lugar (`inverse` sem a divisão por N).
fn fft(re: &mut [f32], im: &mut [f32], inverse: bool) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = 2.0 * std::f32::consts::PI / len as f32 * if inverse { 1.0 } else { -1.0 };
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

/// Redutor de ruído para um fluxo mono a 48 kHz. O ruído estima-se por banda como o mínimo da
/// potência suavizada numa janela de ~1,5 s (o ruído de fundo está sempre lá; a voz não), e cada
/// banda é atenuada pela fração que é ruído, com um piso para não soar «metálico».
/// Latência: `DELAY` amostras (~21 ms).
pub struct Denoiser {
    window: Vec<f32>,
    input: Vec<f32>,
    output: Vec<f32>,
    smooth: Vec<f32>,
    noise: Vec<f32>,
    mins: Vec<Vec<f32>>,
    gains: Vec<f32>,
    frame: usize,
    count: usize,
    /// 0 = passagem direta (sem redução); 1 = redução normal.
    pub strength: f32,
    queue: std::collections::VecDeque<f32>,
}

const OVERSUB: f32 = 2.0;
const FLOOR: f32 = 0.12;
const MIN_WIN: usize = 8; // blocos de 16 tramas ≈ 8 × 170 ms ≈ 1,4 s

impl Default for Denoiser {
    fn default() -> Self {
        Self::new()
    }
}

impl Denoiser {
    pub fn new() -> Denoiser {
        // Raiz da janela de Hann: análise × síntese = Hann, que soma 1 com 50 % de sobreposição.
        let window = (0..N).map(|i| (0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N as f32).cos()).sqrt()).collect();
        let bins = N / 2 + 1;
        Denoiser {
            window,
            input: vec![0.0; N],
            output: vec![0.0; N],
            smooth: vec![0.0; bins],
            noise: vec![f32::MAX; bins],
            mins: vec![vec![f32::MAX; bins]; MIN_WIN],
            gains: vec![1.0; bins],
            frame: 0,
            count: 0,
            strength: 1.0,
            // Arranque com HOP zeros: a fila nunca esvazia.
            queue: std::iter::repeat_n(0.0, HOP).collect(),
        }
    }

    /// Processa amostras mono; devolve exatamente o mesmo número de amostras, atrasadas `DELAY`.
    pub fn process(&mut self, x: &[f32]) -> Vec<f32> {
        for &v in x {
            self.input.copy_within(1.., 0);
            self.input[N - 1] = v;
            self.count += 1;
            if self.count == HOP {
                self.count = 0;
                self.step();
                self.queue.extend(self.output[..HOP].iter().copied());
                self.output.copy_within(HOP.., 0);
                self.output[N - HOP..].fill(0.0);
            }
        }
        (0..x.len()).map(|_| self.queue.pop_front().unwrap_or(0.0)).collect()
    }

    fn step(&mut self) {
        let bins = N / 2 + 1;
        let mut re: Vec<f32> = self.input.iter().zip(&self.window).map(|(a, b)| a * b).collect();
        let mut im = vec![0.0f32; N];
        fft(&mut re, &mut im, false);
        let block = (self.frame / 16) % MIN_WIN;
        if self.frame % 16 == 0 {
            self.mins[block].fill(f32::MAX);
        }
        for k in 0..bins {
            let p = re[k] * re[k] + im[k] * im[k];
            self.smooth[k] = if self.frame == 0 { p } else { 0.8 * self.smooth[k] + 0.2 * p };
            self.mins[block][k] = self.mins[block][k].min(self.smooth[k]);
            self.noise[k] = self.mins.iter().map(|m| m[k]).fold(f32::MAX, f32::min) * 2.5; // o mínimo subestima a média
            let g = if p > 0.0 { (1.0 - OVERSUB * self.noise[k] / p).max(FLOOR) } else { FLOOR };
            let g = 1.0 - self.strength * (1.0 - g);
            // Suavizar no tempo: sobe depressa (voz) e desce devagar (menos artefactos).
            self.gains[k] = if g > self.gains[k] { 0.4 * self.gains[k] + 0.6 * g } else { 0.75 * self.gains[k] + 0.25 * g };
        }
        for k in 0..bins {
            let g = self.gains[k];
            re[k] *= g;
            im[k] *= g;
            if k > 0 && k < N / 2 {
                re[N - k] = re[k];
                im[N - k] = -im[k];
            }
        }
        fft(&mut re, &mut im, true);
        for i in 0..N {
            self.output[i] += re[i] / N as f32 * self.window[i];
        }
        self.frame += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ruído branco determinístico em [-1, 1].
    fn noise(n: usize, seed: u32) -> Vec<f32> {
        let mut s = seed;
        (0..n).map(|_| { s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (s >> 8) as f32 / (1u32 << 23) as f32 - 1.0 }).collect()
    }
    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
    }

    #[test]
    fn fft_ida_e_volta() {
        let mut re: Vec<f32> = (0..64).map(|i| (i as f32 * 0.3).sin() + 0.2).collect();
        let orig = re.clone();
        let mut im = vec![0.0; 64];
        fft(&mut re, &mut im, false);
        // Componente contínua = soma.
        assert!((re[0] - orig.iter().sum::<f32>()).abs() < 1e-3);
        fft(&mut re, &mut im, true);
        assert!(re.iter().zip(&orig).all(|(a, b)| (a / 64.0 - b).abs() < 1e-4));
    }

    #[test]
    fn mesmo_comprimento_e_sinal_limpo_passa() {
        let mut d = Denoiser::new();
        for len in [1, 100, 511, 512, 2000, 7] {
            assert_eq!(d.process(&vec![0.1; len]).len(), len);
        }
        // Em passagem direta, a reconstrução é exata, com o atraso anunciado.
        let mut d = Denoiser::new();
        d.strength = 0.0;
        let tone: Vec<f32> = (0..96_000).map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.4 + (i as f32 * 0.0007).sin() * 0.2).collect();
        let out = d.process(&tone);
        let (a, b) = (&out[48_000..], &tone[48_000 - DELAY..96_000 - DELAY]);
        let err: Vec<f32> = a.iter().zip(b).map(|(x, y)| x - y).collect();
        assert!(rms(&err) < 0.01 * rms(b), "erro {} vs {}", rms(&err), rms(b));
    }

    #[test]
    fn reduz_o_ruido_e_mantem_a_voz() {
        let n = 48_000 * 4;
        let hiss: Vec<f32> = noise(n, 7).iter().map(|v| v * 0.05).collect();
        // Só ruído: atenuado em mais de 12 dB depois de estimado.
        let mut d = Denoiser::new();
        let out = d.process(&hiss);
        let (i, o) = (rms(&hiss[96_000..]), rms(&out[96_000..]));
        assert!(o < i / 4.0, "ruído: {o} vs {i}");
        // «Voz» intermitente (tom de 300 Hz meio segundo sim, meio não) + o mesmo ruído:
        // a relação sinal/ruído melhora pelo menos 6 dB e o tom mantém ≥ 70 % da energia.
        let voice: Vec<f32> = (0..n).map(|k| if (k / 24_000) % 2 == 0 { (k as f32 * 300.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.3 } else { 0.0 }).collect();
        let mix: Vec<f32> = voice.iter().zip(&hiss).map(|(a, b)| a + b).collect();
        let mut d = Denoiser::new();
        let out = d.process(&mix);
        let range = 96_000..n - DELAY;
        let clean: Vec<f32> = range.clone().map(|k| voice[k]).collect();
        let got: Vec<f32> = range.clone().map(|k| out[k + DELAY]).collect();
        let resid_in: Vec<f32> = range.clone().map(|k| mix[k] - voice[k]).collect();
        let resid_out: Vec<f32> = got.iter().zip(&clean).map(|(g, c)| g - c).collect();
        let snr = |sig: &[f32], res: &[f32]| 20.0 * (rms(sig) / rms(res)).log10();
        let (before, after) = (snr(&clean, &resid_in), snr(&clean, &resid_out));
        assert!(after - before > 6.0, "SNR {before:.1} → {after:.1} dB");
        assert!(rms(&got) > 0.7 * rms(&clean), "voz atenuada demais");
    }
}
