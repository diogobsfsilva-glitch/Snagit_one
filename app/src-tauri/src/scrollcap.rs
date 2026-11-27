//! Ciclo da captura com rolagem (SCR-01…05): rolar → esperar que o ecrã estabilize → capturar a região
//! → juntar. Não depende da app (só do monitor e da região), para poder ser ensaiado com uma janela real.

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use xcap::Monitor;

use crate::scroll::{Method, Scroller};
use crate::stitch::{Shot, Step, Stitcher};

/// Valores de `stop`: a correr, parar e guardar, cancelar.
pub const RUNNING: u8 = 0;
pub const STOP: u8 = 1;
pub const CANCEL: u8 = 2;

const MAX_FRAMES: u32 = 300;
const MAX_TIME: Duration = Duration::from_secs(120);

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub frames: u32,
    pub height: u32,
    /// Aviso para o HUD (ex.: rolagem rápida demais, fotograma descartado).
    pub warn: Option<String>,
    pub method: &'static str,
}

pub struct Region {
    /// Região relativa ao monitor, nas unidades do `xcap` (físicas no Windows).
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    /// Centro da região em coordenadas físicas do ecrã (para a UI Automation e a roda).
    pub center: (i32, i32),
}

fn grab(m: &Monitor, r: &Region) -> Result<Shot, String> {
    // ponytail: no macOS cada fotograma pede de novo a lista de janelas ao ScreenCaptureKit (~20 ms);
    // guardar o filtro entre fotogramas se a rolagem ficar lenta.
    #[cfg(target_os = "macos")]
    let img = crate::sck::capture_rect(m.id().map_err(|e| e.to_string())?, r.x as f64, r.y as f64, r.w as f64, r.h as f64)?;
    #[cfg(not(target_os = "macos"))]
    let img = m.capture_region(r.x, r.y, r.w, r.h).map_err(|e| format!("capture_region: {e}"))?;
    Ok(Shot { width: img.width(), height: img.height(), rgba: img.into_raw() })
}

/// Espera que duas capturas seguidas sejam iguais (animações de rolagem suave), até ~900 ms.
fn grab_stable(m: &Monitor, r: &Region) -> Result<Shot, String> {
    std::thread::sleep(Duration::from_millis(70));
    let t = Instant::now();
    let mut last = grab(m, r)?;
    while t.elapsed() < Duration::from_millis(900) {
        std::thread::sleep(Duration::from_millis(50));
        let s = grab(m, r)?;
        if s.rgba == last.rgba {
            return Ok(s);
        }
        last = s;
    }
    Ok(last)
}

/// Corre a captura. Devolve `Ok(None)` se for cancelada.
pub fn run(
    monitor: &Monitor,
    region: &Region,
    stop: &AtomicU8,
    tmp: std::path::PathBuf,
    only_own_window: bool,
    mut on: impl FnMut(Progress),
) -> Result<Option<Shot>, String> {
    let mut scroller = Scroller::new(region.center.0, region.center.1)?;
    let method = match scroller.method() {
        Method::Uia => "uia",
        Method::Ax => "ax",
        Method::Wheel => "roda",
    };
    let mut st = Stitcher::new(grab_stable(monitor, region)?, tmp)?;
    let mut frames = 1;
    on(Progress { frames, height: st.height(), warn: None, method });

    // Passo adaptativo: começar com uma unidade pequena, medir quantos píxeis rola cada uma e
    // apontar para ~55 % da zona que rola (folga larga para a sobreposição mínima).
    let mut units = scroller.start_unit();
    let (mut no_change, mut rejected) = (0, 0);
    let started = Instant::now();
    loop {
        match stop.load(Ordering::SeqCst) {
            CANCEL => {
                st.discard();
                return Ok(None);
            }
            STOP => break,
            _ => {}
        }
        if frames >= MAX_FRAMES || started.elapsed() > MAX_TIME {
            break;
        }
        if only_own_window && !crate::scroll::owned_by_us(region.center.0, region.center.1) {
            st.discard();
            return Err("a janela de ensaio deixou de estar visível; rolagem interrompida".into());
        }
        scroller.down(units)?;
        let shot = grab_stable(monitor, region)?;
        let step = st.push(shot);
        if std::env::var_os("RECORTE_DEBUG_SCROLL").is_some() {
            eprintln!("[rolagem] {units} unidade(s) → {step:?}");
        }
        match step {
            Step::Added { dy, height } => {
                frames += 1;
                no_change = 0;
                rejected = 0;
                let per_unit = dy as f64 / units;
                let target = st.band_height() as f64 * 0.55;
                units = (target / per_unit.max(0.01)).clamp(scroller.min_unit(), scroller.max_unit());
                if scroller.min_unit() >= 1.0 {
                    units = units.floor().max(1.0); // a roda só aceita entalhes inteiros
                }
                on(Progress { frames, height, warn: None, method });
            }
            Step::NoChange => {
                // Pode ser um redesenho lento: tentar mais uma vez antes de dar por terminado.
                no_change += 1;
                if no_change >= if scroller.partial() { 3 } else { 2 } || scroller.percent().map(|p| p >= 99.9).unwrap_or(false) {
                    break;
                }
            }
            Step::TooFast => {
                // SCR-05: avisar logo, voltar atrás e repetir com um passo menor.
                rejected += 1;
                on(Progress { frames, height: st.height(), warn: Some("Rolagem rápida demais: fotograma descartado, a repetir mais devagar".into()), method });
                if rejected > 6 {
                    st.discard();
                    if matches!(scroller.method(), Method::Wheel) && crate::scroll::wheel_page_mode() {
                        return Err("Esta aplicação só rola com a roda do rato e o Windows está configurado para rolar um ecrã inteiro de cada vez (Definições → Bluetooth e dispositivos → Rato). Com essa opção não há sobreposição entre fotogramas.".into());
                    }
                    return Err("O conteúdo muda enquanto rola (animação ou vídeo?): não foi possível juntar os fotogramas.".into());
                }
                scroller.up(units)?;
                if units <= scroller.min_unit() {
                    scroller.finer(); // um entalhe já rola mais do que a região
                }
                units = (units / 2.0).max(scroller.min_unit());
                if scroller.min_unit() >= 1.0 {
                    units = units.floor().max(1.0);
                }
                let _ = grab_stable(monitor, region)?;
            }
            Step::Full => {
                on(Progress { frames, height: st.height(), warn: Some("Altura máxima atingida".into()), method });
                break;
            }
        }
    }
    st.finish().map(Some)
}
