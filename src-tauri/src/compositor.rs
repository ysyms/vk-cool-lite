use crate::telemetry::TelemetrySnapshot;
use crate::usb_display::{FRAME_BYTES, FRAME_HEIGHT, FRAME_WIDTH};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use image::codecs::gif::GifDecoder;
use image::imageops::FilterType;
use image::{AnimationDecoder, DynamicImage, GenericImageView};
use std::fs::File;
use std::io::{BufReader, Read};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const PIXEL_COUNT: usize = (FRAME_WIDTH * FRAME_HEIGHT) as usize;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Builtin,
    Image,
    Gif,
    Video,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum BuiltinTheme {
    Glacier,
    Aurora,
    Precision,
}

impl Default for BuiltinTheme {
    fn default() -> Self {
        Self::Glacier
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DisplayConfig {
    pub media_kind: MediaKind,
    pub builtin_theme: BuiltinTheme,
    pub media_path: Option<String>,
    pub fps: u32, // 0 = Static, 15, 24, 30
    pub brightness: u8,
    pub pushing: bool,
    pub swap_rb: bool,
    pub show_cpu_temp: bool,
    pub show_cpu_usage: bool,
    pub show_cpu_power: bool,
    pub show_cpu_freq: bool,
    pub show_gpu_temp: bool,
    pub show_gpu_usage: bool,
    pub show_gpu_power: bool,
    pub show_gpu_freq: bool,
    pub show_ram_usage: bool,
    pub show_clock: bool,
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self {
            media_kind: MediaKind::Builtin,
            builtin_theme: BuiltinTheme::Glacier,
            media_path: None,
            fps: 24,
            brightness: 88,
            pushing: true,
            swap_rb: true,
            show_cpu_temp: true,
            show_cpu_usage: true,
            show_cpu_power: false,
            show_cpu_freq: false,
            show_gpu_temp: true,
            show_gpu_usage: false,
            show_gpu_power: false,
            show_gpu_freq: false,
            show_ram_usage: false,
            show_clock: true,
        }
    }
}

/// Pre-decoded frame store in compact RGB565 (460 KB/frame — 50% less RAM than RGBA).
pub struct DecodedMedia {
    pub frames_rgb565: Vec<Vec<u16>>,
}

pub struct FrameCompositor {
    frames_rgb565: Vec<Vec<u16>>,
    frame_index: usize,
    font: Option<FontArc>,
    /// Reusable working RGB565 pixel buffer (zero per-frame heap allocation)
    work_pixels: Vec<u16>,
    /// Reusable wire byte buffer (460,800 bytes)
    out_bytes: Vec<u8>,
}

impl FrameCompositor {
    pub fn new(initial_theme: &BuiltinTheme) -> Self {
        let font = load_system_font();
        let frames = vec![generate_builtin_theme(initial_theme)];
        Self {
            frames_rgb565: frames,
            frame_index: 0,
            font,
            work_pixels: vec![0u16; PIXEL_COUNT],
            out_bytes: vec![0u8; FRAME_BYTES],
        }
    }

    pub fn replace_media(&mut self, decoded: DecodedMedia) {
        self.frames_rgb565 = decoded.frames_rgb565;
        self.frame_index = 0;
    }

    pub fn frame_count(&self) -> usize {
        self.frames_rgb565.len()
    }

    /// Return a lightweight 240x240 RGBA8 preview directly from already-decoded RGB565 RAM frames.
    /// Zero FFmpeg overhead, zero browser video hardware decoding (0% Video Decode GPU usage).
    pub fn current_preview_rgba240(&self) -> Vec<u8> {
        const PW: usize = 240;
        const PH: usize = 240;
        let mut rgba = vec![0u8; PW * PH * 4];
        if self.frames_rgb565.is_empty() {
            return rgba;
        }
        let idx = self.frame_index.min(self.frames_rgb565.len() - 1);
        let src = &self.frames_rgb565[idx];
        if src.len() < PIXEL_COUNT {
            return rgba;
        }
        let w = FRAME_WIDTH as usize;
        for py in 0..PH {
            let sy = py * 2;
            let row_off = sy * w;
            let dst_row = py * PW * 4;
            for px_x in 0..PW {
                let px = src[row_off + px_x * 2];
                let r5 = ((px >> 11) & 0x1F) as u8;
                let g6 = ((px >> 5) & 0x3F) as u8;
                let b5 = (px & 0x1F) as u8;
                let di = dst_row + px_x * 4;
                rgba[di] = (r5 << 3) | (r5 >> 2);
                rgba[di + 1] = (g6 << 2) | (g6 >> 4);
                rgba[di + 2] = (b5 << 3) | (b5 >> 2);
                rgba[di + 3] = 255;
            }
        }
        rgba
    }

    /// Compose next frame directly in RGB565 with zero per-frame allocations and integer LUT brightness.
    pub fn render_next_rgb565(
        &mut self,
        cfg: &DisplayConfig,
        telemetry: &TelemetrySnapshot,
        advance_frame: bool,
    ) -> &[u8] {
        if self.frames_rgb565.is_empty() {
            self.frames_rgb565 = vec![generate_builtin_theme(&cfg.builtin_theme)];
        }
        if advance_frame && self.frames_rgb565.len() > 1 {
            self.frame_index = (self.frame_index + 1) % self.frames_rgb565.len();
        } else if self.frame_index >= self.frames_rgb565.len() {
            self.frame_index = 0;
        }

        let src = &self.frames_rgb565[self.frame_index];
        self.work_pixels.copy_from_slice(src);

        let is_light_hud = cfg.media_kind == MediaKind::Builtin && cfg.builtin_theme == BuiltinTheme::Glacier;
        self.draw_hud(cfg, telemetry, is_light_hud);

        // Apply brightness + optional RB channel swap via precomputed integer LUT (zero float ops per pixel)
        let b = cfg.brightness.min(100) as u32;
        let mut r_lut = [0u16; 32];
        let mut g_lut = [0u16; 64];
        let mut b_lut = [0u16; 32];
        for i in 0..32 {
            r_lut[i] = ((i as u32 * b + 50) / 100).min(31) as u16;
            b_lut[i] = r_lut[i];
        }
        for i in 0..64 {
            g_lut[i] = ((i as u32 * b + 50) / 100).min(63) as u16;
        }

        if cfg.swap_rb {
            for (i, &px) in self.work_pixels.iter().enumerate() {
                let r = r_lut[((px >> 11) & 0x1F) as usize];
                let g = g_lut[((px >> 5) & 0x3F) as usize];
                let bl = b_lut[(px & 0x1F) as usize];
                let out_px = (bl << 11) | (g << 5) | r;
                let bytes = out_px.to_le_bytes();
                self.out_bytes[i * 2] = bytes[0];
                self.out_bytes[i * 2 + 1] = bytes[1];
            }
        } else if cfg.brightness >= 100 {
            for (i, &px) in self.work_pixels.iter().enumerate() {
                let bytes = px.to_le_bytes();
                self.out_bytes[i * 2] = bytes[0];
                self.out_bytes[i * 2 + 1] = bytes[1];
            }
        } else {
            for (i, &px) in self.work_pixels.iter().enumerate() {
                let r = r_lut[((px >> 11) & 0x1F) as usize];
                let g = g_lut[((px >> 5) & 0x3F) as usize];
                let bl = b_lut[(px & 0x1F) as usize];
                let out_px = (r << 11) | (g << 5) | bl;
                let bytes = out_px.to_le_bytes();
                self.out_bytes[i * 2] = bytes[0];
                self.out_bytes[i * 2 + 1] = bytes[1];
            }
        }

        &self.out_bytes
    }

    fn draw_hud(&mut self, cfg: &DisplayConfig, t: &TelemetrySnapshot, light_mode: bool) {
        let Some(font) = self.font.clone() else {
            return;
        };

        let (pill_bg, cpu_col, gpu_col, ram_col, sub_col, clock_col, date_col) = if light_mode {
            (
                [255u8, 255, 255, 218],
                [2u8, 132, 199, 255],   // Sky 600
                [5u8, 150, 105, 255],   // Emerald 600
                [99u8, 102, 241, 255],  // Indigo 500
                [51u8, 65, 85, 255],    // Slate 700
                [15u8, 23, 42, 255],    // Slate 900
                [71u8, 85, 105, 255],   // Slate 600
            )
        } else {
            (
                [10u8, 15, 26, 194],
                [56u8, 189, 248, 255],  // Sky 400
                [52u8, 211, 153, 255],  // Emerald 400
                [167u8, 139, 250, 255], // Violet 400
                [203u8, 213, 225, 255], // Slate 300
                [248u8, 250, 252, 255], // Slate 50
                [148u8, 163, 184, 255], // Slate 400
            )
        };

        // Top-left: adaptive CPU pill (1-line or compact 2-line when power/freq enabled)
        let mut cpu_l1 = Vec::new();
        if cfg.show_cpu_temp {
            cpu_l1.push(t.cpu_temp.map(|v| format!("{v}°C")).unwrap_or_else(|| "--°C".to_string()));
        }
        if cfg.show_cpu_usage {
            cpu_l1.push(format!("{}%", t.cpu_usage));
        }
        let mut cpu_l2 = Vec::new();
        if cfg.show_cpu_power {
            cpu_l2.push(t.cpu_power_w.map(|v| format!("{v}W")).unwrap_or_else(|| "--W".to_string()));
        }
        if cfg.show_cpu_freq {
            cpu_l2.push(t.cpu_freq_ghz.map(|v| format!("{v:.2}G")).unwrap_or_else(|| "--G".to_string()));
        }
        if !cpu_l1.is_empty() || !cpu_l2.is_empty() {
            let main_scale = PxScale::from(22.0);
            let sub_scale = PxScale::from(19.0);
            if !cpu_l1.is_empty() && !cpu_l2.is_empty() {
                let s1 = format!("CPU {}", cpu_l1.join(" · "));
                let s2 = cpu_l2.join(" · ");
                let w1 = measure_text_width(&font, main_scale, &s1);
                let w2 = measure_text_width(&font, sub_scale, &s2);
                let pw = (w1.max(w2).ceil() as u32 + 26).clamp(118, 216);
                blend_rounded_rect_565(&mut self.work_pixels, 20, 20, pw, 72, 14, pill_bg);
                draw_text_565(&mut self.work_pixels, &font, main_scale, &s1, 20.0 + (pw as f32 - w1) * 0.5, 29.0, cpu_col);
                draw_text_565(&mut self.work_pixels, &font, sub_scale, &s2, 20.0 + (pw as f32 - w2) * 0.5, 59.0, sub_col);
            } else {
                let s1 = if !cpu_l1.is_empty() {
                    format!("CPU {}", cpu_l1.join(" · "))
                } else {
                    format!("CPU {}", cpu_l2.join(" · "))
                };
                let w1 = measure_text_width(&font, main_scale, &s1);
                let pw = (w1.ceil() as u32 + 26).clamp(112, 216);
                blend_rounded_rect_565(&mut self.work_pixels, 20, 22, pw, 44, 14, pill_bg);
                draw_text_565(&mut self.work_pixels, &font, main_scale, &s1, 20.0 + (pw as f32 - w1) * 0.5, 32.0, cpu_col);
            }
        }

        // Top-right: adaptive GPU pill (1-line or compact 2-line when power/freq enabled)
        let mut gpu_l1 = Vec::new();
        if cfg.show_gpu_temp {
            gpu_l1.push(t.gpu_temp.map(|v| format!("{v}°C")).unwrap_or_else(|| "--°C".to_string()));
        }
        if cfg.show_gpu_usage {
            gpu_l1.push(t.gpu_usage.map(|v| format!("{v}%")).unwrap_or_else(|| "--%".to_string()));
        }
        let mut gpu_l2 = Vec::new();
        if cfg.show_gpu_power {
            gpu_l2.push(t.gpu_power_w.map(|v| format!("{v}W")).unwrap_or_else(|| "--W".to_string()));
        }
        if cfg.show_gpu_freq {
            gpu_l2.push(t.gpu_freq_mhz.map(|v| format!("{v}M")).unwrap_or_else(|| "--M".to_string()));
        }
        if !gpu_l1.is_empty() || !gpu_l2.is_empty() {
            let main_scale = PxScale::from(22.0);
            let sub_scale = PxScale::from(19.0);
            if !gpu_l1.is_empty() && !gpu_l2.is_empty() {
                let s1 = format!("GPU {}", gpu_l1.join(" · "));
                let s2 = gpu_l2.join(" · ");
                let w1 = measure_text_width(&font, main_scale, &s1);
                let w2 = measure_text_width(&font, sub_scale, &s2);
                let pw = (w1.max(w2).ceil() as u32 + 26).clamp(118, 216);
                let x0 = FRAME_WIDTH - 20 - pw;
                blend_rounded_rect_565(&mut self.work_pixels, x0, 20, pw, 72, 14, pill_bg);
                draw_text_565(&mut self.work_pixels, &font, main_scale, &s1, x0 as f32 + (pw as f32 - w1) * 0.5, 29.0, gpu_col);
                draw_text_565(&mut self.work_pixels, &font, sub_scale, &s2, x0 as f32 + (pw as f32 - w2) * 0.5, 59.0, sub_col);
            } else {
                let s1 = if !gpu_l1.is_empty() {
                    format!("GPU {}", gpu_l1.join(" · "))
                } else {
                    format!("GPU {}", gpu_l2.join(" · "))
                };
                let w1 = measure_text_width(&font, main_scale, &s1);
                let pw = (w1.ceil() as u32 + 26).clamp(112, 216);
                let x0 = FRAME_WIDTH - 20 - pw;
                blend_rounded_rect_565(&mut self.work_pixels, x0, 22, pw, 44, 14, pill_bg);
                draw_text_565(&mut self.work_pixels, &font, main_scale, &s1, x0 as f32 + (pw as f32 - w1) * 0.5, 32.0, gpu_col);
            }
        }

        // Center-stage clock for Builtin themes + optional bottom RAM pill
        if cfg.media_kind == MediaKind::Builtin {
            if cfg.show_clock {
                let clock_scale = PxScale::from(92.0);
                let cw = measure_text_width(&font, clock_scale, &t.clock);
                let cx = (FRAME_WIDTH as f32 - cw) * 0.5;
                draw_text_565(&mut self.work_pixels, &font, clock_scale, &t.clock, cx, 184.0, clock_col);

                let date_scale = PxScale::from(22.0);
                let dw = measure_text_width(&font, date_scale, &t.date_str);
                let dx = (FRAME_WIDTH as f32 - dw) * 0.5;
                draw_text_565(&mut self.work_pixels, &font, date_scale, &t.date_str, dx, 286.0, date_col);
            }
            if cfg.show_ram_usage {
                let label = format!("RAM {}%", t.ram_usage);
                let scale = PxScale::from(22.0);
                let rw = measure_text_width(&font, scale, &label);
                let pw = (rw.ceil() as u32 + 30).clamp(118, 200);
                let x0 = (FRAME_WIDTH - pw) / 2;
                let y0 = FRAME_HEIGHT - 66;
                blend_rounded_rect_565(&mut self.work_pixels, x0, y0, pw, 42, 14, pill_bg);
                draw_text_565(&mut self.work_pixels, &font, scale, &label, x0 as f32 + (pw as f32 - rw) * 0.5, (y0 + 10) as f32, ram_col);
            }
        } else {
            // Custom Video/GIF/Image: bottom pill(s) — clock & optional RAM side-by-side
            match (cfg.show_clock, cfg.show_ram_usage) {
                (true, true) => {
                    let clock_scale = PxScale::from(38.0);
                    let cw = measure_text_width(&font, clock_scale, &t.clock);
                    let c_pw = (cw.ceil() as u32 + 36).clamp(138, 196);

                    let ram_label = format!("RAM {}%", t.ram_usage);
                    let ram_scale = PxScale::from(24.0);
                    let rw = measure_text_width(&font, ram_scale, &ram_label);
                    let r_pw = (rw.ceil() as u32 + 28).clamp(118, 176);

                    let gap = 12u32;
                    let total_w = c_pw + gap + r_pw;
                    let start_x = (FRAME_WIDTH.saturating_sub(total_w)) / 2;
                    let y0 = FRAME_HEIGHT - 78;

                    blend_rounded_rect_565(&mut self.work_pixels, start_x, y0, c_pw, 54, 16, pill_bg);
                    draw_text_565(&mut self.work_pixels, &font, clock_scale, &t.clock, start_x as f32 + (c_pw as f32 - cw) * 0.5, (y0 + 8) as f32, clock_col);

                    let rx0 = start_x + c_pw + gap;
                    blend_rounded_rect_565(&mut self.work_pixels, rx0, y0, r_pw, 54, 16, pill_bg);
                    draw_text_565(&mut self.work_pixels, &font, ram_scale, &ram_label, rx0 as f32 + (r_pw as f32 - rw) * 0.5, (y0 + 15) as f32, ram_col);
                }
                (true, false) => {
                    let clock_scale = PxScale::from(42.0);
                    let cw = measure_text_width(&font, clock_scale, &t.clock);
                    let pw = (cw.ceil() as u32 + 44).clamp(152, 240);
                    let x0 = (FRAME_WIDTH - pw) / 2;
                    blend_rounded_rect_565(&mut self.work_pixels, x0, FRAME_HEIGHT - 84, pw, 60, 18, pill_bg);
                    let cx = (FRAME_WIDTH as f32 - cw) * 0.5;
                    draw_text_565(&mut self.work_pixels, &font, clock_scale, &t.clock, cx, (FRAME_HEIGHT - 75) as f32, clock_col);
                }
                (false, true) => {
                    let ram_label = format!("RAM {}%", t.ram_usage);
                    let ram_scale = PxScale::from(24.0);
                    let rw = measure_text_width(&font, ram_scale, &ram_label);
                    let pw = (rw.ceil() as u32 + 34).clamp(128, 200);
                    let x0 = (FRAME_WIDTH - pw) / 2;
                    let y0 = FRAME_HEIGHT - 70;
                    blend_rounded_rect_565(&mut self.work_pixels, x0, y0, pw, 46, 15, pill_bg);
                    draw_text_565(&mut self.work_pixels, &font, ram_scale, &ram_label, x0 as f32 + (pw as f32 - rw) * 0.5, (y0 + 11) as f32, ram_col);
                }
                (false, false) => {}
            }
        }
    }
}

/// Lock-free media decoding function — safe to run on background threads without blocking UI or USB push.
pub fn decode_media_frames(
    kind: &MediaKind,
    theme: &BuiltinTheme,
    path: Option<&str>,
    target_fps: u32,
) -> Result<DecodedMedia, String> {
    let detected = match path {
        Some(p) if *kind != MediaKind::Builtin => detect_media_kind(p),
        _ => kind.clone(),
    };

    match detected {
        MediaKind::Builtin => Ok(DecodedMedia {
            frames_rgb565: vec![generate_builtin_theme(theme)],
        }),
        MediaKind::Image => {
            let p = path.ok_or("未提供图片路径")?;
            let img = image::open(p).map_err(|e| format!("无法打开图片: {e}"))?;
            let frame = resize_cover_480_to_rgb565(&img);
            Ok(DecodedMedia {
                frames_rgb565: vec![frame],
            })
        }
        MediaKind::Gif => {
            let p = path.ok_or("未提供 GIF 路径")?;
            let file = File::open(p).map_err(|e| format!("无法打开 GIF: {e}"))?;
            let decoder = GifDecoder::new(BufReader::new(file))
                .map_err(|e| format!("GIF 解码失败: {e}"))?;
            let frames = decoder
                .into_frames()
                .collect_frames()
                .map_err(|e| format!("GIF 帧读取失败: {e}"))?;

            let limit = if target_fps == 0 { 1 } else { 300 };
            let mut out = Vec::with_capacity(frames.len().min(limit));
            for f in frames.into_iter().take(limit) {
                let dyn_img = DynamicImage::ImageRgba8(f.into_buffer());
                out.push(resize_cover_480_to_rgb565(&dyn_img));
            }
            if out.is_empty() {
                return Err("GIF 中没有有效帧".to_string());
            }
            Ok(DecodedMedia { frames_rgb565: out })
        }
        MediaKind::Video => {
            let p = path.ok_or("未提供视频路径")?;
            let max_frames = if target_fps == 0 { 1 } else if target_fps >= 60 { 360 } else { 240 };
            let fps = if target_fps == 0 { 1 } else { target_fps.clamp(10, 60) };
            let frames = decode_video_with_ffmpeg(p, fps, max_frames)?;
            Ok(DecodedMedia { frames_rgb565: frames })
        }
    }
}

pub fn detect_media_kind(path: &str) -> MediaKind {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "gif" => MediaKind::Gif,
        "png" | "jpg" | "jpeg" | "webp" | "bmp" => MediaKind::Image,
        _ => MediaKind::Video,
    }
}

/// Generate crisp 480x480 procedural themes matching modern desktop & white/dark PC builds.
fn generate_builtin_theme(theme: &BuiltinTheme) -> Vec<u16> {
    let mut pixels = vec![0u16; PIXEL_COUNT];
    let w = FRAME_WIDTH as f32;
    let h = FRAME_HEIGHT as f32;

    match theme {
        BuiltinTheme::Glacier => {
            // Crisp Ice-White / Sky-Mist gradient with delicate concentric architectural ring & 60 micro-ticks
            for y in 0..FRAME_HEIGHT {
                for x in 0..FRAME_WIDTH {
                    let u = x as f32 / w;
                    let v = y as f32 / h;
                    let dx = x as f32 - 240.0;
                    let dy = y as f32 - 240.0;
                    let dist = (dx * dx + dy * dy).sqrt();

                    // Diagonal icy pearl gradient (#F8FBFF -> #DCEBF8)
                    let t = (u * 0.45 + v * 0.55).clamp(0.0, 1.0);
                    let mut r = 247.0 - t * 26.0;
                    let mut g = 250.0 - t * 14.0;
                    let mut b = 255.0 - t * 6.0;

                    // Soft radial pastel sky glow near top-center
                    let gx = x as f32 - 240.0;
                    let gy = y as f32 - 190.0;
                    let glow = (1.0 - ((gx * gx + gy * gy).sqrt() / 250.0).min(1.0)).powf(2.0);
                    r -= glow * 10.0;
                    g += glow * 2.0;

                    // Delicate precision outer ring at r=196..198
                    if (dist - 196.0).abs() < 1.3 {
                        r = r * 0.78 + 14.0 * 0.22;
                        g = g * 0.78 + 165.0 * 0.22;
                        b = b * 0.78 + 233.0 * 0.22;
                    }

                    // 60 micro-ticks along r=182..190
                    if (181.0..=191.0).contains(&dist) {
                        let angle = dy.atan2(dx).rem_euclid(std::f32::consts::TAU);
                        let step = std::f32::consts::TAU / 60.0;
                        let nearest = (angle / step).round();
                        let diff = (angle - nearest * step).abs() * dist;
                        let major = (nearest as i32) % 5 == 0;
                        if diff < if major { 1.3 } else { 0.75 } && (major || dist >= 185.0) {
                            let mix = if major { 0.42 } else { 0.18 };
                            r = r * (1.0 - mix) + 14.0 * mix;
                            g = g * (1.0 - mix) + 116.0 * mix;
                            b = b * (1.0 - mix) + 184.0 * mix;
                        }
                    }

                    pixels[(y * FRAME_WIDTH + x) as usize] = pack_rgb565(
                        r.clamp(0.0, 255.0) as u8,
                        g.clamp(0.0, 255.0) as u8,
                        b.clamp(0.0, 255.0) as u8,
                    );
                }
            }
        }
        BuiltinTheme::Aurora => {
            // Smooth silk aurora ribbons on deep midnight slate
            for y in 0..FRAME_HEIGHT {
                for x in 0..FRAME_WIDTH {
                    let u = x as f32 / w;
                    let v = y as f32 / h;

                    let wave1 = (u * 4.2 + v * 1.4).sin() * 0.16 + 0.42;
                    let band1 = (-((v - wave1) * 5.2).powi(2)).exp();

                    let wave2 = (u * 3.1 - v * 1.1 + 1.8).cos() * 0.14 + 0.60;
                    let band2 = (-((v - wave2) * 4.5).powi(2)).exp();

                    let dx = u - 0.5;
                    let dy = v - 0.5;
                    let vig = (1.0 - (dx * dx + dy * dy).sqrt() * 0.65).clamp(0.45, 1.0);

                    let r = (10.0 + band1 * 22.0 + band2 * 95.0) * vig;
                    let g = (18.0 + band1 * 185.0 + band2 * 105.0) * vig;
                    let b = (36.0 + band1 * 210.0 + band2 * 225.0) * vig;

                    pixels[(y * FRAME_WIDTH + x) as usize] = pack_rgb565(
                        r.clamp(0.0, 255.0) as u8,
                        g.clamp(0.0, 255.0) as u8,
                        b.clamp(0.0, 255.0) as u8,
                    );
                }
            }
        }
        BuiltinTheme::Precision => {
            // Matte charcoal instrument dial with luminous cyan bezel ticks
            for y in 0..FRAME_HEIGHT {
                for x in 0..FRAME_WIDTH {
                    let dx = x as f32 - 240.0;
                    let dy = y as f32 - 240.0;
                    let dist = (dx * dx + dy * dy).sqrt();

                    let radial = (1.0 - (dist / 290.0).min(1.0)).powf(1.6);
                    let mut r = 14.0 + radial * 14.0;
                    let mut g = 18.0 + radial * 18.0;
                    let mut b = 26.0 + radial * 24.0;

                    if (dist - 204.0).abs() < 1.2 || (dist - 166.0).abs() < 0.9 {
                        r += 16.0;
                        g += 28.0;
                        b += 38.0;
                    }

                    if (174.0..=196.0).contains(&dist) {
                        let angle = dy.atan2(dx).rem_euclid(std::f32::consts::TAU);
                        let step = std::f32::consts::TAU / 60.0;
                        let nearest = (angle / step).round();
                        let diff = (angle - nearest * step).abs() * dist;
                        let major = (nearest as i32) % 5 == 0;
                        if diff < if major { 1.4 } else { 0.8 } && (major || dist >= 184.0) {
                            if major {
                                r = 56.0;
                                g = 189.0;
                                b = 248.0;
                            } else {
                                r = 71.0;
                                g = 85.0;
                                b = 105.0;
                            }
                        }
                    }

                    pixels[(y * FRAME_WIDTH + x) as usize] = pack_rgb565(
                        r.clamp(0.0, 255.0) as u8,
                        g.clamp(0.0, 255.0) as u8,
                        b.clamp(0.0, 255.0) as u8,
                    );
                }
            }
        }
    }

    pixels
}

fn load_system_font() -> Option<FontArc> {
    let candidates = [
        r"C:\Windows\Fonts\segoeuib.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\consolab.ttf",
        r"C:\Windows\Fonts\arialbd.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ];
    for p in candidates {
        if Path::new(p).exists() {
            if let Ok(bytes) = std::fs::read(p) {
                if let Ok(font) = FontArc::try_from_vec(bytes) {
                    return Some(font);
                }
            }
        }
    }
    None
}

fn resize_cover_480_to_rgb565(img: &DynamicImage) -> Vec<u16> {
    let (w, h) = img.dimensions();
    let target = FRAME_WIDTH;
    let scale = (target as f32 / w as f32).max(target as f32 / h as f32);
    let new_w = (w as f32 * scale).round().max(target as f32) as u32;
    let new_h = (h as f32 * scale).round().max(target as f32) as u32;
    let resized = img.resize_exact(new_w, new_h, FilterType::Triangle);
    let crop_x = (new_w.saturating_sub(target)) / 2;
    let crop_y = (new_h.saturating_sub(target)) / 2;
    let cropped = resized.crop_imm(crop_x, crop_y, target, target).to_rgb8();

    let mut out = Vec::with_capacity(PIXEL_COUNT);
    for px in cropped.as_raw().chunks_exact(3) {
        out.push(pack_rgb565(px[0], px[1], px[2]));
    }
    out
}

fn decode_video_with_ffmpeg(path: &str, fps: u32, max_frames: usize) -> Result<Vec<Vec<u16>>, String> {
    let ffmpeg_bin = if Path::new(r"C:\tools\ffmpeg\bin\ffmpeg.exe").exists() {
        r"C:\tools\ffmpeg\bin\ffmpeg.exe"
    } else {
        "ffmpeg"
    };

    let vf = format!(
        "fps={fps},scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}",
        w = FRAME_WIDTH,
        h = FRAME_HEIGHT
    );

    let mut child = Command::new(ffmpeg_bin)
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            path,
            "-vf",
            &vf,
            "-frames:v",
            &max_frames.to_string(),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb565le",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("无法启动 ffmpeg: {e}"))?;

    let mut raw = Vec::new();
    if let Some(mut stdout) = child.stdout.take() {
        stdout
            .read_to_end(&mut raw)
            .map_err(|e| format!("读取 ffmpeg 输出失败: {e}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("等待 ffmpeg 失败: {e}"))?;

    if !output.status.success() && raw.is_empty() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ffmpeg 解码错误: {err}"));
    }

    let frames: Vec<Vec<u16>> = raw
        .chunks_exact(FRAME_BYTES)
        .map(|chunk| {
            let mut f = Vec::with_capacity(PIXEL_COUNT);
            for pair in chunk.chunks_exact(2) {
                f.push(u16::from_le_bytes([pair[0], pair[1]]));
            }
            f
        })
        .collect();

    if frames.is_empty() {
        return Err("未能从视频中解码出有效帧".to_string());
    }
    Ok(frames)
}

#[inline]
fn pack_rgb565(r: u8, g: u8, b: u8) -> u16 {
    (((r as u16) & 0xF8) << 8) | (((g as u16) & 0xFC) << 3) | ((b as u16) >> 3)
}

#[inline]
fn blend_pixel_565(dst: &mut u16, sr: u8, sg: u8, sb: u8, alpha: u16) {
    if alpha == 0 {
        return;
    }
    if alpha >= 255 {
        *dst = pack_rgb565(sr, sg, sb);
        return;
    }
    let px = *dst;
    let dr = (((px >> 11) & 0x1F) * 255 / 31) as u16;
    let dg = (((px >> 5) & 0x3F) * 255 / 63) as u16;
    let db = ((px & 0x1F) * 255 / 31) as u16;
    let inv = 255 - alpha;
    let r = ((sr as u16 * alpha + dr * inv) / 255) as u8;
    let g = ((sg as u16 * alpha + dg * inv) / 255) as u8;
    let b = ((sb as u16 * alpha + db * inv) / 255) as u8;
    *dst = pack_rgb565(r, g, b);
}

fn blend_rounded_rect_565(pixels: &mut [u16], x0: u32, y0: u32, w: u32, h: u32, radius: u32, rgba: [u8; 4]) {
    let alpha = rgba[3] as u16;
    let r_sq = (radius * radius) as i32;

    for dy in 0..h {
        let py = y0 + dy;
        if py >= FRAME_HEIGHT {
            continue;
        }
        let row_off = (py * FRAME_WIDTH) as usize;
        for dx in 0..w {
            let px = x0 + dx;
            if px >= FRAME_WIDTH {
                continue;
            }
            let cx = if dx < radius {
                Some(radius as i32 - dx as i32)
            } else if dx >= w - radius {
                Some(dx as i32 - (w - radius - 1) as i32)
            } else {
                None
            };
            let cy = if dy < radius {
                Some(radius as i32 - dy as i32)
            } else if dy >= h - radius {
                Some(dy as i32 - (h - radius - 1) as i32)
            } else {
                None
            };
            if let (Some(rx), Some(ry)) = (cx, cy) {
                if rx * rx + ry * ry > r_sq {
                    continue;
                }
            }
            blend_pixel_565(&mut pixels[row_off + px as usize], rgba[0], rgba[1], rgba[2], alpha);
        }
    }
}

fn measure_text_width(font: &FontArc, scale: PxScale, text: &str) -> f32 {
    let scaled = font.as_scaled(scale);
    let mut total_w = 0.0f32;
    let mut prev = None;
    for ch in text.chars() {
        let gid = scaled.glyph_id(ch);
        if let Some(p) = prev {
            total_w += scaled.kern(p, gid);
        }
        total_w += scaled.h_advance(gid);
        prev = Some(gid);
    }
    total_w
}

fn draw_text_565(
    pixels: &mut [u16],
    font: &FontArc,
    scale: PxScale,
    text: &str,
    mut x_cursor: f32,
    y_top: f32,
    rgba: [u8; 4],
) {
    let scaled = font.as_scaled(scale);
    let baseline = y_top + scaled.ascent();
    let mut prev = None;
    let base_alpha = rgba[3] as f32;

    for ch in text.chars() {
        let gid = scaled.glyph_id(ch);
        if let Some(p) = prev {
            x_cursor += scaled.kern(p, gid);
        }
        let glyph = gid.with_scale_and_position(scale, ab_glyph::point(x_cursor, baseline));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, cov| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                if px >= 0 && py >= 0 && px < FRAME_WIDTH as i32 && py < FRAME_HEIGHT as i32 {
                    let a = (cov * base_alpha).round().clamp(0.0, 255.0) as u16;
                    let idx = (py as u32 * FRAME_WIDTH + px as u32) as usize;
                    blend_pixel_565(&mut pixels[idx], rgba[0], rgba[1], rgba[2], a);
                }
            });
        }
        x_cursor += scaled.h_advance(gid);
        prev = Some(gid);
    }
}
