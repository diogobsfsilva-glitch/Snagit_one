//! Captura em monitores HDR (CAP-07), Windows.
//!
//! Num monitor em modo HDR, a captura GDI devolve cores lavadas ou cortadas. Aqui usa-se a Desktop
//! Duplication em FP16 (scRGB linear, 1,0 = 80 nits), normaliza-se pelo «brilho do conteúdo SDR»
//! configurado no Windows (o branco de uma janela normal fica branco), reduz-se o que passa do branco
//! (realces HDR) mantendo o tom e codifica-se em sRGB.
//!
//! O mesmo caminho funciona num monitor SDR (com branco de referência de 80 nits); é assim que o
//! autoteste o valida sem um monitor HDR: a imagem FP16 mapeada tem de coincidir com a captura GDI.

/// Meia precisão (IEEE 754 binary16) → f32.
pub fn half_to_f32(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = ((h >> 10) & 0x1f) as i32;
    let frac = (h & 0x3ff) as f32;
    match exp {
        0 => sign * frac * 2f32.powi(-24),
        31 => if frac == 0.0 { sign * f32::INFINITY } else { f32::NAN },
        _ => sign * (1.0 + frac / 1024.0) * 2f32.powi(exp - 15),
    }
}

/// Linear → sRGB (0–1).
fn srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// RGBA FP16 scRGB (linhas com `pitch` em bytes) → RGBA 8 bits sRGB.
pub fn tonemap(data: &[u8], width: usize, height: usize, pitch: usize, sdr_white_nits: f32) -> Vec<u8> {
    let k = 80.0 / sdr_white_nits.max(1.0);
    let mut out = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        let row = &data[y * pitch..y * pitch + width * 8];
        for px in row.chunks_exact(8) {
            let mut c = [0f32; 3];
            for (i, v) in c.iter_mut().enumerate() {
                *v = (half_to_f32(u16::from_le_bytes([px[i * 2], px[i * 2 + 1]])) * k).max(0.0);
            }
            // Até ao branco SDR fica intacto; os realces HDR (> 1) reduzem-se mantendo a proporção
            // entre canais, para não mudarem de tom (um realce laranja não fica amarelo).
            let m = c[0].max(c[1]).max(c[2]);
            if m > 1.0 {
                for v in c.iter_mut() {
                    *v /= m;
                }
            }
            for v in c {
                out.push((srgb(v) * 255.0 + 0.5) as u8);
            }
            out.push(255);
        }
    }
    out
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub hdr: bool,
    pub sdr_white_nits: f32,
    pub max_nits: f32,
}

#[cfg(windows)]
pub use imp::{capture, info};

#[cfg(not(windows))]
pub fn info(_x: i32, _y: i32) -> Option<Info> {
    None
}
#[cfg(not(windows))]
pub fn capture(_x: i32, _y: i32, _sdr_white: f32) -> Result<(u32, u32, Vec<u8>), String> {
    Err("não disponível".into())
}

#[cfg(windows)]
mod imp {
    use super::{tonemap, Info};
    use windows::core::Interface;
    use windows::Win32::Devices::Display::*;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::Graphics::Dxgi::*;

    fn e(err: windows::core::Error) -> String {
        format!("DXGI: {}", err.message())
    }

    /// Adaptador e saída DXGI do monitor que contém o ponto (píxeis físicos).
    fn output_at(x: i32, y: i32) -> Option<(IDXGIAdapter1, IDXGIOutput6, DXGI_OUTPUT_DESC1)> {
        unsafe {
            let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
            let mut a = 0;
            while let Ok(ad) = f.EnumAdapters1(a) {
                let mut o = 0;
                while let Ok(out) = ad.EnumOutputs(o) {
                    if let Ok(o6) = out.cast::<IDXGIOutput6>() {
                        if let Ok(d) = o6.GetDesc1() {
                            let r = d.DesktopCoordinates;
                            if x >= r.left && x < r.right && y >= r.top && y < r.bottom {
                                return Some((ad, o6, d));
                            }
                        }
                    }
                    o += 1;
                }
                a += 1;
            }
            None
        }
    }

    /// «Brilho do conteúdo SDR» do monitor (nits), pela API DisplayConfig.
    fn sdr_white(device_name: &[u16; 32]) -> Option<f32> {
        unsafe {
            let (mut np, mut nm) = (0u32, 0u32);
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).ok().ok()?;
            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
            QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None).ok().ok()?;
            for p in &paths[..np as usize] {
                let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
                src.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
                src.header.size = std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
                src.header.adapterId = p.sourceInfo.adapterId;
                src.header.id = p.sourceInfo.id;
                if DisplayConfigGetDeviceInfo(&mut src.header) != 0 || src.viewGdiDeviceName != *device_name {
                    continue;
                }
                let mut w = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
                w.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL;
                w.header.size = std::mem::size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32;
                w.header.adapterId = p.targetInfo.adapterId;
                w.header.id = p.targetInfo.id;
                if DisplayConfigGetDeviceInfo(&mut w.header) == 0 {
                    return Some(w.SDRWhiteLevel as f32 / 1000.0 * 80.0);
                }
            }
            None
        }
    }

    /// Estado HDR do monitor que contém o ponto.
    pub fn info(x: i32, y: i32) -> Option<Info> {
        let (_, _, d) = output_at(x, y)?;
        let hdr = d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
        Some(Info { hdr, sdr_white_nits: if hdr { sdr_white(&d.DeviceName).unwrap_or(200.0) } else { 80.0 }, max_nits: d.MaxLuminance })
    }

    /// Captura o monitor inteiro em FP16 e mapeia para sRGB 8 bits com o branco `sdr_white` (nits).
    pub fn capture(x: i32, y: i32, sdr_white: f32) -> Result<(u32, u32, Vec<u8>), String> {
        let (ad, o6, _) = output_at(x, y).ok_or("monitor não encontrado")?;
        unsafe {
            let (mut dev, mut ctx) = (None, None);
            D3D11CreateDevice(&ad, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))
                .map_err(e)?;
            let (dev, ctx): (ID3D11Device, ID3D11DeviceContext) = (dev.ok_or("sem dispositivo")?, ctx.ok_or("sem contexto")?);
            let dup = o6.cast::<IDXGIOutput5>().map_err(e)?.DuplicateOutput1(&dev, 0, &[DXGI_FORMAT_R16G16B16A16_FLOAT]).map_err(e)?;
            // A primeira imagem pode vir vazia (sem apresentação ainda): tentar algumas vezes.
            let mut tex: Option<ID3D11Texture2D> = None;
            for _ in 0..10 {
                let mut fi = DXGI_OUTDUPL_FRAME_INFO::default();
                let mut res = None;
                if dup.AcquireNextFrame(200, &mut fi, &mut res).is_err() {
                    continue;
                }
                if fi.LastPresentTime != 0 || tex.is_none() {
                    if let Some(r) = res {
                        let t: ID3D11Texture2D = r.cast().map_err(e)?;
                        let mut d = D3D11_TEXTURE2D_DESC::default();
                        t.GetDesc(&mut d);
                        d.Usage = D3D11_USAGE_STAGING;
                        d.BindFlags = 0;
                        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                        d.MiscFlags = 0;
                        let mut staging = None;
                        dev.CreateTexture2D(&d, None, Some(&mut staging)).map_err(e)?;
                        let staging = staging.ok_or("sem textura")?;
                        ctx.CopyResource(&staging, &t);
                        tex = Some(staging);
                    }
                }
                let _ = dup.ReleaseFrame();
                if fi.LastPresentTime != 0 && tex.is_some() {
                    break;
                }
            }
            let tex = tex.ok_or("a duplicação do ecrã não devolveu imagem")?;
            let mut d = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut d);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&tex, 0, D3D11_MAP_READ, 0, Some(&mut m)).map_err(e)?;
            let len = m.RowPitch as usize * d.Height as usize;
            let data = std::slice::from_raw_parts(m.pData as *const u8, len);
            let rgba = tonemap(data, d.Width as usize, d.Height as usize, m.RowPitch as usize, sdr_white);
            ctx.Unmap(&tex, 0);
            Ok((d.Width, d.Height, rgba))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meia_precisao() {
        assert_eq!(half_to_f32(0x3c00), 1.0);
        assert_eq!(half_to_f32(0x0000), 0.0);
        assert_eq!(half_to_f32(0x4000), 2.0);
        assert_eq!(half_to_f32(0xc000), -2.0);
        assert!((half_to_f32(0x3555) - 0.333).abs() < 0.001);
    }

    #[test]
    fn mapeamento_de_tons() {
        // 1 píxel: branco SDR (1,0 a 80 nits), cinzento 18 % e um realce de 4,0.
        let px = |v: f32| -> [u8; 8] {
            let h = match v { x if x == 1.0 => 0x3c00u16, x if x == 4.0 => 0x4400, _ => 0x31c3 }; // 0,18 ≈ 0x31c3
            let b = h.to_le_bytes();
            [b[0], b[1], b[0], b[1], b[0], b[1], 0, 0x3c]
        };
        let data: Vec<u8> = [px(1.0), px(0.18), px(4.0)].concat();
        let out = tonemap(&data, 3, 1, 24, 80.0);
        assert!(out[0] >= 253, "branco SDR: {}", out[0]);
        assert!((out[4] as i32 - 118).abs() <= 3, "cinzento 18 % em sRGB ≈ 118: {}", out[4]);
        assert_eq!(out[8], 255, "realce reduzido sem passar de 255");
        // Com o brilho SDR a 240 nits, o branco SDR do Windows vale 3,0 em scRGB e volta a branco.
        let three: Vec<u8> = [0x00u8, 0x42, 0x00, 0x42, 0x00, 0x42, 0, 0x3c].to_vec(); // 3,0
        assert!(tonemap(&three, 1, 1, 8, 240.0)[0] >= 253);
    }
}
