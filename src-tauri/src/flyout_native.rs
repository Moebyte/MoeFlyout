//! Pure Win32 + Direct2D + DirectWrite + Always-Active Win11 Acrylic Flyout renderer.
//! Supports mouse edge/corner drag-resizing, custom dimensions, and lossless vector scaling.

#[cfg(windows)]
pub mod imp {
    use crate::audio::{AudioController, VolumeState};
    use crate::config::AppConfig;
    use crate::keyboard::{LockKeyEvent, LockKeyKind};
    use crate::theme::SystemTheme;
    use std::ffi::c_void;
    use windows::core::{s, w};
    use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW,
        D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
        D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U,
    };
    use windows::Win32::Graphics::Direct2D::{
        D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1StrokeStyle,
        D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP,
        D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
        D2D1_GAMMA_2_2, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINE_JOIN_ROUND,
        D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE,
        D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
        D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    };
    use windows::Win32::Graphics::DirectWrite::{
        DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
        DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
        DWRITE_WORD_WRAPPING_NO_WRAP,
    };
    use windows::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_NONE,
        DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_ROUND,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MONITORINFO,
        MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT,
    };
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetModuleHandleW, GetProcAddress};
    use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowLongPtrW,
        GetWindowRect, KillTimer, LoadCursorW, RegisterClassW, SetCursor, SetTimer,
        SetWindowLongPtrW, SetWindowPos, ShowWindow, GWLP_USERDATA, HWND_TOPMOST, IDC_ARROW,
        IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
        SW_HIDE, SW_SHOWNOACTIVATE, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
        WM_MOUSEWHEEL, WM_PAINT, WM_SETCURSOR, WM_TIMER, WNDCLASSW, WS_CLIPCHILDREN,
        WS_CLIPSIBLINGS, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };

    const TIMER_AUTOHIDE: usize = 1;
    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
    const EDGE_GRIP_DIP: f32 = 6.0;

    #[repr(C)]
    struct AccentPolicy {
        accent_state: u32,
        accent_flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }

    #[repr(C)]
    struct WindowCompositionAttribData {
        attrib: u32,
        pv_data: *mut c_void,
        cb_data: usize,
    }

    #[derive(Debug, Clone)]
    pub enum FlyoutContent {
        Volume(VolumeState),
        LockKey(LockKeyEvent),
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum ResizeEdge {
        None,
        Left,
        Right,
        Top,
        Bottom,
        TopLeft,
        TopRight,
        BottomLeft,
        BottomRight,
    }

    pub type OnResizeCallback = Box<dyn Fn(bool, u16, u16) + Send + Sync>;

    struct FlyoutState {
        hwnd: HWND,
        d2d_factory: ID2D1Factory,
        dwrite_factory: IDWriteFactory,
        render_target: Option<ID2D1HwndRenderTarget>,
        stroke_round: ID2D1StrokeStyle,
        audio: AudioController,
        on_resize: OnResizeCallback,

        content: Option<FlyoutContent>,
        config: AppConfig,
        theme: SystemTheme,
        logical_w: f32,
        logical_h: f32,
        dpi: u32,

        hovered: bool,
        hover_mute: bool,
        dragging_slider: bool,
        tracking_leave: bool,

        // Direct mouse edge-drag resize state
        hover_edge: ResizeEdge,
        resizing_edge: ResizeEdge,
        resize_start_cursor: POINT,
        resize_start_rect: RECT,

        // Cached interactive hit-test regions in logical DIPs
        mute_rect: D2D_RECT_F,
        slider_rect: D2D_RECT_F,
    }

    pub struct NativeFlyout {
        state: Box<FlyoutState>,
    }

    impl NativeFlyout {
        pub fn new(
            audio: AudioController,
            config: AppConfig,
            theme: SystemTheme,
            on_resize: OnResizeCallback,
        ) -> Result<Self, String> {
            unsafe {
                let hinstance: HINSTANCE = GetModuleHandleW(None)
                    .map_err(|e| format!("GetModuleHandleW failed: {e}"))?
                    .into();
                let class_name = w!("MoeFlyoutNativeHudClass");

                let wc = WNDCLASSW {
                    lpfnWndProc: Some(flyout_wnd_proc),
                    hInstance: hinstance,
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: class_name,
                    ..Default::default()
                };
                RegisterClassW(&wc);

                let hwnd = CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                    class_name,
                    w!("MoeFlyout"),
                    WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                    0,
                    0,
                    256,
                    58,
                    None,
                    None,
                    hinstance,
                    None,
                )
                .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

                let d2d_factory: ID2D1Factory =
                    D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                        .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?;
                let dwrite_factory: IDWriteFactory =
                    DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                        .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?;

                let stroke_props = D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 4.0,
                    ..Default::default()
                };
                let stroke_round = d2d_factory
                    .CreateStrokeStyle(&stroke_props, None)
                    .map_err(|e| format!("CreateStrokeStyle failed: {e}"))?;

                let dpi = {
                    let d = GetDpiForWindow(hwnd);
                    if d > 0 { d } else { 96 }
                };

                let is_dark = resolve_is_dark(&config, &theme);
                configure_acrylic_hwnd(hwnd, is_dark);

                let mut state = Box::new(FlyoutState {
                    hwnd,
                    d2d_factory,
                    dwrite_factory,
                    render_target: None,
                    stroke_round,
                    audio,
                    on_resize,
                    content: None,
                    config,
                    theme,
                    logical_w: 256.0,
                    logical_h: 58.0,
                    dpi,
                    hovered: false,
                    hover_mute: false,
                    dragging_slider: false,
                    tracking_leave: false,
                    hover_edge: ResizeEdge::None,
                    resizing_edge: ResizeEdge::None,
                    resize_start_cursor: POINT::default(),
                    resize_start_rect: RECT::default(),
                    mute_rect: D2D_RECT_F::default(),
                    slider_rect: D2D_RECT_F::default(),
                });

                SetWindowLongPtrW(
                    hwnd,
                    GWLP_USERDATA,
                    state.as_mut() as *mut FlyoutState as isize,
                );

                Ok(Self { state })
            }
        }

        pub fn show(&mut self, content: FlyoutContent, config: AppConfig, theme: SystemTheme) {
            // Avoid interrupting an active user drag-resize
            if self.state.resizing_edge != ResizeEdge::None {
                self.state.content = Some(content);
                unsafe {
                    self.state.paint();
                }
                return;
            }

            let (lw, lh) = flyout_dimensions(&config, &content);
            let is_dark = resolve_is_dark(&config, &theme);

            self.state.content = Some(content);
            self.state.config = config.clone();
            self.state.theme = theme;
            self.state.logical_w = lw;
            self.state.logical_h = lh;

            unsafe {
                let hwnd = self.state.hwnd;
                let dpi = {
                    let d = GetDpiForWindow(hwnd);
                    if d > 0 { d } else { 96 }
                };
                self.state.dpi = dpi;
                let scale = dpi as f32 / 96.0;

                let phys_w = (lw * scale).round() as i32;
                let phys_h = (lh * scale).round() as i32;
                let ox = (config.offset_x as f32 * scale).round() as i32;
                let oy = (config.offset_y as f32 * scale).round() as i32;
                let edge_margin = (16.0 * scale).round() as i32;

                let work = target_work_area(config.follow_cursor_monitor);
                let work_w = work.right - work.left;
                let is_top = config.flyout_position.starts_with("top-");

                let x = match config.flyout_position.as_str() {
                    "top-left" | "bottom-left" => work.left + edge_margin + ox,
                    "top-right" | "bottom-right" => work.right - phys_w - edge_margin - ox,
                    _ => work.left + (work_w - phys_w) / 2 + ox,
                };
                let y = if is_top {
                    work.top + edge_margin + oy
                } else {
                    work.bottom - phys_h - oy
                };

                update_acrylic_theme(hwnd, is_dark);

                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    phys_w,
                    phys_h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

                self.state.ensure_render_target(phys_w as u32, phys_h as u32);
                self.state.paint();

                if !self.state.hovered && !self.state.dragging_slider {
                    let _ = SetTimer(hwnd, TIMER_AUTOHIDE, config.duration_ms as u32, None);
                }
            }
        }
    }

    impl Drop for NativeFlyout {
        fn drop(&mut self) {
            unsafe {
                SetWindowLongPtrW(self.state.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.state.hwnd);
            }
        }
    }

    impl FlyoutState {
        unsafe fn ensure_render_target(&mut self, phys_w: u32, phys_h: u32) {
            if let Some(ref rt) = self.render_target {
                let sz = rt.GetPixelSize();
                if sz.width != phys_w || sz.height != phys_h {
                    if rt
                        .Resize(&D2D_SIZE_U {
                            width: phys_w.max(1),
                            height: phys_h.max(1),
                        })
                        .is_err()
                    {
                        self.render_target = None;
                    }
                }
                if let Some(ref rt) = self.render_target {
                    rt.SetDpi(self.dpi as f32, self.dpi as f32);
                    return;
                }
            }

            let props = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: self.dpi as f32,
                dpiY: self.dpi as f32,
                ..Default::default()
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: self.hwnd,
                pixelSize: D2D_SIZE_U {
                    width: phys_w.max(1),
                    height: phys_h.max(1),
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            if let Ok(rt) = self
                .d2d_factory
                .CreateHwndRenderTarget(&props, &hwnd_props)
            {
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.render_target = Some(rt);
            }
        }

        fn hit_test_edge(&self, dip_x: f32, dip_y: f32) -> ResizeEdge {
            let left = dip_x <= EDGE_GRIP_DIP;
            let right = dip_x >= self.logical_w - EDGE_GRIP_DIP;
            let top = dip_y <= EDGE_GRIP_DIP;
            let bottom = dip_y >= self.logical_h - EDGE_GRIP_DIP;

            match (left, right, top, bottom) {
                (true, _, true, _) => ResizeEdge::TopLeft,
                (_, true, true, _) => ResizeEdge::TopRight,
                (true, _, _, true) => ResizeEdge::BottomLeft,
                (_, true, _, true) => ResizeEdge::BottomRight,
                (true, _, _, _) => ResizeEdge::Left,
                (_, true, _, _) => ResizeEdge::Right,
                (_, _, true, _) => ResizeEdge::Top,
                (_, _, _, true) => ResizeEdge::Bottom,
                _ => ResizeEdge::None,
            }
        }

        unsafe fn apply_cursor_for_edge(&self, edge: ResizeEdge) {
            let idc = match edge {
                ResizeEdge::Left | ResizeEdge::Right => IDC_SIZEWE,
                ResizeEdge::Top | ResizeEdge::Bottom => IDC_SIZENS,
                ResizeEdge::TopLeft | ResizeEdge::BottomRight => IDC_SIZENWSE,
                ResizeEdge::TopRight | ResizeEdge::BottomLeft => IDC_SIZENESW,
                ResizeEdge::None => IDC_ARROW,
            };
            if let Ok(hcur) = LoadCursorW(None, idc) {
                SetCursor(hcur);
            }
        }

        unsafe fn handle_edge_drag(&mut self) {
            let mut cur = POINT::default();
            if GetCursorPos(&mut cur).is_err() {
                return;
            }
            let dx = cur.x - self.resize_start_cursor.x;
            let dy = cur.y - self.resize_start_cursor.y;
            let scale = self.dpi as f32 / 96.0;

            let is_vol = matches!(self.content, Some(FlyoutContent::Volume(_)));
            let (min_w_dip, max_w_dip, min_h_dip, max_h_dip) = if is_vol {
                (180.0_f32, 520.0_f32, 40.0_f32, 140.0_f32)
            } else {
                (160.0_f32, 480.0_f32, 44.0_f32, 140.0_f32)
            };
            let min_w = (min_w_dip * scale).round() as i32;
            let max_w = (max_w_dip * scale).round() as i32;
            let min_h = (min_h_dip * scale).round() as i32;
            let max_h = (max_h_dip * scale).round() as i32;

            let mut l = self.resize_start_rect.left;
            let mut r = self.resize_start_rect.right;
            let mut t = self.resize_start_rect.top;
            let mut b = self.resize_start_rect.bottom;

            match self.resizing_edge {
                ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft => {
                    let nw = (r - (l + dx)).clamp(min_w, max_w);
                    l = r - nw;
                }
                ResizeEdge::Right | ResizeEdge::TopRight | ResizeEdge::BottomRight => {
                    let nw = ((r + dx) - l).clamp(min_w, max_w);
                    r = l + nw;
                }
                _ => {}
            }

            match self.resizing_edge {
                ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight => {
                    let nh = (b - (t + dy)).clamp(min_h, max_h);
                    t = b - nh;
                }
                ResizeEdge::Bottom | ResizeEdge::BottomLeft | ResizeEdge::BottomRight => {
                    let nh = ((b + dy) - t).clamp(min_h, max_h);
                    b = t + nh;
                }
                _ => {}
            }

            let phys_w = (r - l).max(min_w);
            let phys_h = (b - t).max(min_h);
            self.logical_w = phys_w as f32 / scale;
            self.logical_h = phys_h as f32 / scale;

            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                l,
                t,
                phys_w,
                phys_h,
                SWP_NOACTIVATE,
            );
            self.ensure_render_target(phys_w as u32, phys_h as u32);
            self.paint();
        }

        unsafe fn paint(&mut self) {
            let Some(content) = self.content.clone() else {
                return;
            };
            let Some(rt) = self.render_target.clone() else {
                return;
            };

            let is_dark = resolve_is_dark(&self.config, &self.theme);
            let accent_hex = if self.config.follow_accent_color {
                self.theme.accent_color.as_str()
            } else if is_dark {
                "#60cdff"
            } else {
                "#0067c0"
            };
            let accent = parse_hex_color(accent_hex, 1.0);
            let text_primary = if is_dark {
                color(1.0, 1.0, 1.0, 0.95)
            } else {
                color(0.08, 0.08, 0.10, 0.92)
            };
            let text_muted = if is_dark {
                color(1.0, 1.0, 1.0, 0.56)
            } else {
                color(0.08, 0.08, 0.10, 0.56)
            };

            let w = self.logical_w;
            let h = self.logical_h;

            rt.BeginDraw();
            rt.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));

            // Subtle glass top light refraction gradient
            let stops = if is_dark {
                [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: color(1.0, 1.0, 1.0, 0.07),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: color(1.0, 1.0, 1.0, 0.0),
                    },
                ]
            } else {
                [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: color(1.0, 1.0, 1.0, 0.24),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: color(1.0, 1.0, 1.0, 0.03),
                    },
                ]
            };
            if let Ok(stop_col) =
                rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            {
                let gprops = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: pt(0.0, 0.0),
                    endPoint: pt(0.0, h),
                };
                if let Ok(gbrush) = rt.CreateLinearGradientBrush(&gprops, None, &stop_col) {
                    rt.FillRectangle(&rect(0.0, 0.0, w, h), &gbrush);
                }
            }

            match content {
                FlyoutContent::Volume(vol) => {
                    self.draw_volume(&rt, &vol, is_dark, accent, text_primary, text_muted);
                }
                FlyoutContent::LockKey(lock) => {
                    self.draw_lock_key(&rt, &lock, is_dark, accent, text_primary);
                }
            }

            if rt.EndDraw(None, None).is_err() {
                self.render_target = None;
            }
        }

        unsafe fn draw_volume(
            &mut self,
            rt: &ID2D1HwndRenderTarget,
            vol: &VolumeState,
            is_dark: bool,
            accent: D2D1_COLOR_F,
            text_primary: D2D1_COLOR_F,
            text_muted: D2D1_COLOR_F,
        ) {
            let compact = self.config.compact_mode;
            let show_dev = !compact && self.config.volume_show_device_name;
            let w = self.logical_w;
            let h = self.logical_h;

            // Proportionally scale typography/icons with height so dragging larger/smaller looks balanced
            let base_h = if show_dev { 72.0 } else { 58.0 };
            let k = (h / base_h).clamp(0.75, 1.85);
            let pad_x = (15.0 * k).clamp(11.0, 26.0);
            let row_cy = if show_dev { h - 22.0 * k } else { h * 0.5 };

            if show_dev {
                let dev_font = (self.config.font_size as f32 * 0.70 * k).clamp(9.0, 22.0);
                if let Ok(fmt) = create_text_format(
                    &self.dwrite_factory,
                    dev_font,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                ) {
                    let dev_rect = rect(pad_x + 4.0, 6.0 * k, w - pad_x - 4.0, 24.0 * k);
                    if let Ok(brush) = rt.CreateSolidColorBrush(&text_muted, None) {
                        let wide: Vec<u16> = vol.device_name.encode_utf16().collect();
                        rt.DrawText(
                            &wide,
                            &fmt,
                            &dev_rect,
                            &brush,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
            }

            // 1. Mute button
            let btn_sz = (32.0 * k).clamp(24.0, 52.0);
            let btn_l = pad_x;
            let btn_t = row_cy - btn_sz * 0.5;
            self.mute_rect = rect(btn_l, btn_t, btn_l + btn_sz, btn_t + btn_sz);

            if self.hover_mute && self.hover_edge == ResizeEdge::None {
                let hover_col = if is_dark {
                    color(1.0, 1.0, 1.0, 0.10)
                } else {
                    color(0.0, 0.0, 0.0, 0.06)
                };
                if let Ok(hb) = rt.CreateSolidColorBrush(&hover_col, None) {
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: self.mute_rect,
                            radiusX: 6.0 * k,
                            radiusY: 6.0 * k,
                        },
                        &hb,
                    );
                }
            }

            let icon_col = if vol.muted {
                if is_dark {
                    color(1.0, 1.0, 1.0, 0.45)
                } else {
                    color(0.0, 0.0, 0.0, 0.42)
                }
            } else {
                text_primary
            };
            self.draw_speaker_icon(
                rt,
                btn_l + btn_sz * 0.5,
                row_cy,
                (18.0 * k).clamp(14.0, 30.0),
                vol.volume,
                vol.muted,
                icon_col,
            );

            // 2. Slider track + active fill + hover-revealed WinUI 3 thumb
            let num_w = (30.0 * k).clamp(24.0, 52.0);
            let gap = (10.0 * k).clamp(8.0, 18.0);
            let track_l = btn_l + btn_sz + gap;
            let track_r = w - pad_x - num_w - gap;
            let track_w = (track_r - track_l).max(36.0);
            let track_h = (4.0 * k).clamp(3.2, 7.5);
            let track_t = row_cy - track_h * 0.5;

            self.slider_rect = rect(
                track_l - 4.0,
                row_cy - 14.0 * k,
                track_r + 4.0,
                row_cy + 14.0 * k,
            );

            let track_bg = if is_dark {
                color(1.0, 1.0, 1.0, 0.24)
            } else {
                color(0.0, 0.0, 0.0, 0.30)
            };
            let fill_col = if vol.muted {
                if is_dark {
                    color(1.0, 1.0, 1.0, 0.40)
                } else {
                    color(0.0, 0.0, 0.0, 0.36)
                }
            } else {
                accent
            };

            if let Ok(tb) = rt.CreateSolidColorBrush(&track_bg, None) {
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: rect(track_l, track_t, track_r, track_t + track_h),
                        radiusX: track_h * 0.5,
                        radiusY: track_h * 0.5,
                    },
                    &tb,
                );
            }

            let frac = if vol.muted {
                0.0
            } else {
                (vol.volume.min(100) as f32) / 100.0
            };
            let fill_w = track_w * frac;
            if fill_w > 0.5 {
                if let Ok(fb) = rt.CreateSolidColorBrush(&fill_col, None) {
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: rect(
                                track_l,
                                track_t,
                                track_l + fill_w.max(track_h),
                                track_t + track_h,
                            ),
                            radiusX: track_h * 0.5,
                            radiusY: track_h * 0.5,
                        },
                        &fb,
                    );
                }
            }

            if (self.hovered && self.hover_edge == ResizeEdge::None) || self.dragging_slider {
                let thumb_x = track_l + fill_w;
                let outer_r = (7.5 * k).clamp(6.0, 12.0);
                let inner_r = if self.dragging_slider {
                    outer_r * 0.40
                } else {
                    outer_r * 0.50
                };

                if let Ok(sb) = rt.CreateSolidColorBrush(&color(0.0, 0.0, 0.0, 0.20), None) {
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(thumb_x, row_cy + 0.8),
                            radiusX: outer_r + 0.6,
                            radiusY: outer_r + 0.6,
                        },
                        &sb,
                    );
                }
                let ring_col = if is_dark {
                    color(0.24, 0.24, 0.27, 1.0)
                } else {
                    color(1.0, 1.0, 1.0, 1.0)
                };
                if let Ok(rb) = rt.CreateSolidColorBrush(&ring_col, None) {
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(thumb_x, row_cy),
                            radiusX: outer_r,
                            radiusY: outer_r,
                        },
                        &rb,
                    );
                }
                if let Ok(ib) = rt.CreateSolidColorBrush(&fill_col, None) {
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(thumb_x, row_cy),
                            radiusX: inner_r,
                            radiusY: inner_r,
                        },
                        &ib,
                    );
                }
            }

            // 3. Volume percentage number
            let num_col = if vol.muted { text_muted } else { text_primary };
            let num_font_size = (self.config.font_size as f32 * 0.97 * k).clamp(10.0, 34.0);
            if let Ok(fmt) = create_text_format(
                &self.dwrite_factory,
                num_font_size,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            ) {
                if let Ok(nb) = rt.CreateSolidColorBrush(&num_col, None) {
                    let num_str: Vec<u16> = vol.volume.to_string().encode_utf16().collect();
                    let num_w_eff = (num_font_size * 2.05).max(num_w);
                    let num_rect = rect(
                        w - pad_x - num_w_eff,
                        row_cy - num_font_size * 0.95,
                        w - pad_x,
                        row_cy + num_font_size * 0.95,
                    );
                    rt.DrawText(
                        &num_str,
                        &fmt,
                        &num_rect,
                        &nb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }
        }

        unsafe fn draw_speaker_icon(
            &self,
            rt: &ID2D1HwndRenderTarget,
            cx: f32,
            cy: f32,
            size: f32,
            vol: u32,
            muted: bool,
            col: D2D1_COLOR_F,
        ) {
            let Ok(brush) = rt.CreateSolidColorBrush(&col, None) else {
                return;
            };
            let s = size / 24.0;
            let ox = cx - size * 0.5;
            let oy = cy - size * 0.5;
            let stroke = 1.8 * s;

            if let Ok(geo) = self.d2d_factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(pt(ox + 3.0 * s, oy + 9.0 * s), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLines(&[
                        pt(ox + 7.2 * s, oy + 9.0 * s),
                        pt(ox + 12.2 * s, oy + 5.0 * s),
                        pt(ox + 12.2 * s, oy + 19.0 * s),
                        pt(ox + 7.2 * s, oy + 15.0 * s),
                        pt(ox + 3.0 * s, oy + 15.0 * s),
                    ]);
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                }
                rt.DrawGeometry(&geo, &brush, stroke, &self.stroke_round);
            }

            if muted || vol == 0 {
                rt.DrawLine(
                    pt(ox + 16.0 * s, oy + 9.2 * s),
                    pt(ox + 21.2 * s, oy + 14.4 * s),
                    &brush,
                    stroke,
                    &self.stroke_round,
                );
                rt.DrawLine(
                    pt(ox + 21.2 * s, oy + 9.2 * s),
                    pt(ox + 16.0 * s, oy + 14.4 * s),
                    &brush,
                    stroke,
                    &self.stroke_round,
                );
            } else {
                if vol >= 30 {
                    draw_arc_wave(
                        &self.d2d_factory,
                        rt,
                        &brush,
                        &self.stroke_round,
                        ox + 15.6 * s,
                        oy + 8.6 * s,
                        ox + 15.6 * s,
                        oy + 15.4 * s,
                        4.2 * s,
                        stroke,
                    );
                }
                if vol >= 68 {
                    draw_arc_wave(
                        &self.d2d_factory,
                        rt,
                        &brush,
                        &self.stroke_round,
                        ox + 18.8 * s,
                        oy + 5.8 * s,
                        ox + 18.8 * s,
                        oy + 18.2 * s,
                        7.5 * s,
                        stroke,
                    );
                }
            }
        }

        unsafe fn draw_lock_key(
            &mut self,
            rt: &ID2D1HwndRenderTarget,
            lock: &LockKeyEvent,
            is_dark: bool,
            accent: D2D1_COLOR_F,
            text_primary: D2D1_COLOR_F,
        ) {
            self.mute_rect = D2D_RECT_F::default();
            self.slider_rect = D2D_RECT_F::default();

            let w = self.logical_w;
            let h = self.logical_h;
            let k = (h / 60.0).clamp(0.72, 1.85);
            let active = lock.is_on || lock.key == LockKeyKind::Insert;
            let label = format_lock_label(&self.config.language, lock.key, lock.is_on);
            let font_size = (self.config.font_size as f32 * k).clamp(10.0, 34.0);
            let icon_sz = (font_size * 1.38).clamp(15.0, 40.0);

            let Ok(fmt) = create_text_format(
                &self.dwrite_factory,
                font_size,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            ) else {
                return;
            };
            let wide: Vec<u16> = label.encode_utf16().collect();
            let text_w = self
                .dwrite_factory
                .CreateTextLayout(&wide, &fmt, (w - 28.0).max(40.0), 40.0 * k)
                .ok()
                .and_then(|layout| {
                    let mut m = Default::default();
                    layout.GetMetrics(&mut m).ok()?;
                    Some(m.width)
                })
                .unwrap_or(104.0 * k);

            let gap = 13.0 * k;
            let total_w = icon_sz + gap + text_w;
            let start_x = ((w - total_w) * 0.5).max(12.0);
            let row_cy = h * 0.43;

            let icon_col = if active {
                text_primary
            } else if is_dark {
                color(1.0, 1.0, 1.0, 0.82)
            } else {
                color(0.08, 0.08, 0.10, 0.82)
            };

            self.draw_lock_icon(
                rt,
                start_x + icon_sz * 0.5,
                row_cy,
                icon_sz,
                active,
                icon_col,
            );

            if let Ok(tb) = rt.CreateSolidColorBrush(&text_primary, None) {
                let tr = rect(
                    start_x + icon_sz + gap,
                    row_cy - font_size * 0.95,
                    w - 8.0,
                    row_cy + font_size * 0.95,
                );
                rt.DrawText(
                    &wide,
                    &fmt,
                    &tr,
                    &tb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }

            // Signature centered bottom indicator bar:
            // ON: sleek wider vibrant accent pill; OFF: shorter soft pastel accent tint
            let bar_w = if active {
                (74.0 * k).clamp(46.0, w * 0.58)
            } else {
                (48.0 * k).clamp(32.0, w * 0.42)
            };
            let bar_h = (3.6 * k).clamp(3.0, 6.5);
            let bar_l = (w - bar_w) * 0.5;
            let bar_t = h - (10.5 * k).clamp(8.0, 18.0);
            let bar_col = if active {
                accent
            } else {
                color(accent.r, accent.g, accent.b, if is_dark { 0.34 } else { 0.28 })
            };

            if let Ok(bb) = rt.CreateSolidColorBrush(&bar_col, None) {
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: rect(bar_l, bar_t, bar_l + bar_w, bar_t + bar_h),
                        radiusX: bar_h * 0.5,
                        radiusY: bar_h * 0.5,
                    },
                    &bb,
                );
            }
        }

        unsafe fn draw_lock_icon(
            &self,
            rt: &ID2D1HwndRenderTarget,
            cx: f32,
            cy: f32,
            size: f32,
            closed: bool,
            col: D2D1_COLOR_F,
        ) {
            let Ok(brush) = rt.CreateSolidColorBrush(&col, None) else {
                return;
            };
            let s = size / 24.0;
            let ox = cx - size * 0.5;
            let oy = cy - size * 0.5;
            let stroke = 1.85 * s;

            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: rect(ox + 4.0 * s, oy + 10.5 * s, ox + 20.0 * s, oy + 21.0 * s),
                    radiusX: 2.8 * s,
                    radiusY: 2.8 * s,
                },
                &brush,
                stroke,
                &self.stroke_round,
            );

            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: pt(ox + 12.0 * s, oy + 15.8 * s),
                    radiusX: 1.45 * s,
                    radiusY: 1.45 * s,
                },
                &brush,
            );

            if let Ok(geo) = self.d2d_factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(pt(ox + 7.5 * s, oy + 10.5 * s), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLine(pt(ox + 7.5 * s, oy + 7.2 * s));
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: pt(ox + 16.5 * s, oy + 7.2 * s),
                        size: D2D_SIZE_F {
                            width: 4.5 * s,
                            height: 4.5 * s,
                        },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                    if closed {
                        sink.AddLine(pt(ox + 16.5 * s, oy + 10.5 * s));
                    }
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                }
                rt.DrawGeometry(&geo, &brush, stroke, &self.stroke_round);
            }
        }

        fn apply_slider_from_x(&mut self, dip_x: f32) {
            let track_l = self.slider_rect.left + 4.0;
            let track_r = self.slider_rect.right - 4.0;
            let width = (track_r - track_l).max(1.0);
            let frac = ((dip_x - track_l) / width).clamp(0.0, 1.0);
            let level = (frac * 100.0).round() as u32;
            if let Some(FlyoutContent::Volume(ref mut v)) = self.content {
                v.volume = level;
                if level > 0 {
                    v.muted = false;
                }
            }
            self.audio.set_volume(level);
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    unsafe extern "system" fn flyout_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut FlyoutState;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let st = &mut *ptr;

        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_SETCURSOR => {
                let edge = if st.resizing_edge != ResizeEdge::None {
                    st.resizing_edge
                } else {
                    st.hover_edge
                };
                st.apply_cursor_for_edge(edge);
                LRESULT(1)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                st.paint();
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == TIMER_AUTOHIDE {
                    let _ = KillTimer(hwnd, TIMER_AUTOHIDE);
                    if !st.hovered
                        && !st.dragging_slider
                        && st.resizing_edge == ResizeEdge::None
                    {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if st.resizing_edge != ResizeEdge::None {
                    st.handle_edge_drag();
                    return LRESULT(0);
                }

                let scale = st.dpi as f32 / 96.0;
                let dip_x = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
                let dip_y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;

                if !st.tracking_leave {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    st.tracking_leave = true;
                }

                let was_hovered = st.hovered;
                let was_hover_mute = st.hover_mute;
                let prev_edge = st.hover_edge;

                st.hovered = true;
                st.hover_edge = if st.dragging_slider {
                    ResizeEdge::None
                } else {
                    st.hit_test_edge(dip_x, dip_y)
                };
                st.hover_mute =
                    st.hover_edge == ResizeEdge::None && point_in_rect(dip_x, dip_y, st.mute_rect);
                let _ = KillTimer(hwnd, TIMER_AUTOHIDE);

                if st.hover_edge != prev_edge {
                    st.apply_cursor_for_edge(st.hover_edge);
                }

                if st.dragging_slider {
                    st.apply_slider_from_x(dip_x);
                } else if !was_hovered || was_hover_mute != st.hover_mute || prev_edge != st.hover_edge
                {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                st.hovered = false;
                st.hover_mute = false;
                st.hover_edge = ResizeEdge::None;
                st.tracking_leave = false;
                if !st.dragging_slider && st.resizing_edge == ResizeEdge::None {
                    let dur = st.config.duration_ms.min(1000) as u32;
                    let _ = SetTimer(hwnd, TIMER_AUTOHIDE, dur, None);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let scale = st.dpi as f32 / 96.0;
                let dip_x = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
                let dip_y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;

                let edge = st.hit_test_edge(dip_x, dip_y);
                if edge != ResizeEdge::None {
                    st.resizing_edge = edge;
                    let _ = GetCursorPos(&mut st.resize_start_cursor);
                    let _ = GetWindowRect(hwnd, &mut st.resize_start_rect);
                    let _ = KillTimer(hwnd, TIMER_AUTOHIDE);
                    let _ = SetCapture(hwnd);
                    st.apply_cursor_for_edge(edge);
                    return LRESULT(0);
                }

                if matches!(st.content, Some(FlyoutContent::Volume(_))) {
                    if point_in_rect(dip_x, dip_y, st.mute_rect) {
                        st.audio.toggle_mute();
                    } else if point_in_rect(dip_x, dip_y, st.slider_rect) {
                        st.dragging_slider = true;
                        let _ = SetCapture(hwnd);
                        st.apply_slider_from_x(dip_x);
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                if st.resizing_edge != ResizeEdge::None {
                    st.resizing_edge = ResizeEdge::None;
                    let _ = ReleaseCapture();

                    // Persist new logical dimensions (normalized back to 100% scale base)
                    let user_scale = (st.config.flyout_scale as f32 / 100.0).clamp(0.7, 1.8);
                    let is_vol = matches!(st.content, Some(FlyoutContent::Volume(_)));
                    let base_w = (st.logical_w / user_scale).round() as u16;
                    let base_h = (st.logical_h / user_scale).round() as u16;
                    (st.on_resize)(is_vol, base_w, base_h);

                    if !st.hovered {
                        let dur = st.config.duration_ms.min(1200) as u32;
                        let _ = SetTimer(hwnd, TIMER_AUTOHIDE, dur, None);
                    }
                    return LRESULT(0);
                }

                if st.dragging_slider {
                    st.dragging_slider = false;
                    let _ = ReleaseCapture();
                    if !st.hovered {
                        let dur = st.config.duration_ms.min(1000) as u32;
                        let _ = SetTimer(hwnd, TIMER_AUTOHIDE, dur, None);
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                if matches!(st.content, Some(FlyoutContent::Volume(_))) {
                    let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                    let step = st.config.volume_scroll_step.max(1) as i32;
                    if delta > 0 {
                        st.audio.step_volume(step);
                    } else if delta < 0 {
                        st.audio.step_volume(-step);
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    fn flyout_dimensions(config: &AppConfig, content: &FlyoutContent) -> (f32, f32) {
        let scale = (config.flyout_scale as f32 / 100.0).clamp(0.7, 1.8);
        let compact_factor = if config.compact_mode { 0.88 } else { 1.0 };

        match content {
            FlyoutContent::Volume(_) => {
                let extra_h = if !config.compact_mode && config.volume_show_device_name {
                    14.0
                } else {
                    0.0
                };
                let w = (config.volume_width as f32 * scale * compact_factor).clamp(160.0, 620.0);
                let h = ((config.volume_height as f32 + extra_h) * scale * compact_factor)
                    .clamp(38.0, 180.0);
                (w, h)
            }
            FlyoutContent::LockKey(_) => {
                let w = (config.lock_width as f32 * scale * compact_factor).clamp(140.0, 560.0);
                let h = (config.lock_height as f32 * scale * compact_factor).clamp(40.0, 180.0);
                (w, h)
            }
        }
    }

    fn format_lock_label(lang: &str, key: LockKeyKind, is_on: bool) -> String {
        if lang == "en" {
            match key {
                LockKeyKind::Insert => "Insert Pressed".to_string(),
                LockKeyKind::CapsLock => format!("Caps Lock {}", if is_on { "ON" } else { "OFF" }),
                LockKeyKind::NumLock => format!("Num Lock {}", if is_on { "ON" } else { "OFF" }),
                LockKeyKind::ScrollLock => {
                    format!("Scroll Lock {}", if is_on { "ON" } else { "OFF" })
                }
            }
        } else {
            match key {
                LockKeyKind::Insert => "Insert 键已按下".to_string(),
                LockKeyKind::CapsLock => format!("大写锁定 {}", if is_on { "开启" } else { "关闭" }),
                LockKeyKind::NumLock => format!("数字锁定 {}", if is_on { "开启" } else { "关闭" }),
                LockKeyKind::ScrollLock => {
                    format!("滚动锁定 {}", if is_on { "开启" } else { "关闭" })
                }
            }
        }
    }

    fn resolve_is_dark(cfg: &AppConfig, sys: &SystemTheme) -> bool {
        cfg.theme == "dark" || (cfg.theme == "system" && sys.is_dark)
    }

    unsafe fn configure_acrylic_hwnd(hwnd: HWND, is_dark: bool) {
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

        let backdrop_none = DWMSBT_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop_none as *const _ as *const _,
            std::mem::size_of_val(&backdrop_none) as u32,
        );

        let corner_pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_pref as *const _ as *const _,
            std::mem::size_of_val(&corner_pref) as u32,
        );

        update_acrylic_theme(hwnd, is_dark);
    }

    unsafe fn update_acrylic_theme(hwnd: HWND, is_dark: bool) {
        let dark_val = BOOL::from(is_dark);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_val as *const _ as *const _,
            std::mem::size_of_val(&dark_val) as u32,
        );

        type SwcaFn = unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;
        let Ok(user32) = GetModuleHandleA(s!("user32.dll")) else {
            return;
        };
        let Some(proc_addr) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else {
            return;
        };
        let swca: SwcaFn = std::mem::transmute(proc_addr);

        let (r, g, b, a): (u32, u32, u32, u32) = if is_dark {
            (24, 24, 30, 162)
        } else {
            (240, 243, 248, 134)
        };
        let gradient_color = r | (g << 8) | (b << 16) | (a << 24);

        let mut policy = AccentPolicy {
            accent_state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
            accent_flags: 0,
            gradient_color,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attrib: WCA_ACCENT_POLICY,
            pv_data: &mut policy as *mut _ as *mut c_void,
            cb_data: std::mem::size_of_val(&policy),
        };
        let _ = swca(hwnd, &mut data);
    }

    fn target_work_area(follow_cursor: bool) -> RECT {
        unsafe {
            let pt = if follow_cursor {
                let mut cursor = POINT::default();
                if GetCursorPos(&mut cursor).is_ok() {
                    cursor
                } else {
                    POINT { x: 0, y: 0 }
                }
            } else {
                POINT { x: 0, y: 0 }
            };

            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut info).as_bool() {
                return info.rcWork;
            }
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            }
        }
    }

    unsafe fn create_text_format(
        factory: &IDWriteFactory,
        size: f32,
        align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
    ) -> windows::core::Result<IDWriteTextFormat> {
        let fmt = factory.CreateTextFormat(
            w!("Segoe UI Variable"),
            None,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("zh-CN"),
        )?;
        let _ = fmt.SetTextAlignment(align);
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        if let Ok(ellipsis) = factory.CreateEllipsisTrimmingSign(&fmt) {
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let _ = fmt.SetTrimming(&trim, &ellipsis);
        }
        Ok(fmt)
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_arc_wave(
        factory: &ID2D1Factory,
        rt: &ID2D1HwndRenderTarget,
        brush: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
        style: &ID2D1StrokeStyle,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        radius: f32,
        stroke: f32,
    ) {
        if let Ok(geo) = factory.CreatePathGeometry() {
            if let Ok(sink) = geo.Open() {
                sink.BeginFigure(pt(x1, y1), D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: pt(x2, y2),
                    size: D2D_SIZE_F {
                        width: radius,
                        height: radius,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                let _ = sink.Close();
            }
            rt.DrawGeometry(&geo, brush, stroke, style);
        }
    }

    fn parse_hex_color(hex: &str, alpha: f32) -> D2D1_COLOR_F {
        let clean = hex.trim_start_matches('#');
        if clean.len() == 6 {
            if let (Ok(r), Ok(g), Ok(b)) = (
                u8::from_str_radix(&clean[0..2], 16),
                u8::from_str_radix(&clean[2..4], 16),
                u8::from_str_radix(&clean[4..6], 16),
            ) {
                return color(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, alpha);
            }
        }
        color(0.0, 0.404, 0.753, alpha)
    }

    #[inline]
    fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r, g, b, a }
    }

    #[inline]
    fn pt(x: f32, y: f32) -> D2D_POINT_2F {
        D2D_POINT_2F { x, y }
    }

    #[inline]
    fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
        D2D_RECT_F {
            left,
            top,
            right,
            bottom,
        }
    }

    #[inline]
    fn point_in_rect(x: f32, y: f32, r: D2D_RECT_F) -> bool {
        x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
    }

    #[allow(dead_code)]
    const _CENTER: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT =
        DWRITE_TEXT_ALIGNMENT_CENTER;
}

#[cfg(windows)]
pub use imp::{FlyoutContent, NativeFlyout};
