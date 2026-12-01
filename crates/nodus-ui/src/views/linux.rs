//! A WebKitGTK page embedded in the GPUI X11 window.

use std::sync::Arc;

use gpui::{RenderImage, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle, WindowHandle, XlibWindowHandle};
use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt as _};
use wry::WebViewExtUnix as _;

/// GPUI uses XCB and Wry accepts an Xlib window. Both identify the parent
/// by the same XID on the X server GTK and GPUI connected to.
pub(super) fn parent(window: &Window) -> anyhow::Result<WindowHandle<'_>> {
    let handle = HasWindowHandle::window_handle(window)?;
    let RawWindowHandle::Xcb(xcb) = handle.as_raw() else {
        anyhow::bail!("WebKitGTK views require an X11 window");
    };
    let mut xlib = XlibWindowHandle::new(xcb.window.get().into());
    xlib.visual_id = xcb.visual_id.map_or(0, |id| id.get().into());
    // SAFETY: the XID is borrowed from this window for the returned handle's lifetime.
    Ok(unsafe { WindowHandle::borrow_raw(xlib.into()) })
}

/// GPUI owns the main loop. Service WebKit on that same thread while any
/// page exists. Bound each pass so input to the board always gets a turn.
pub(super) fn pump(cx: &gpui::App) -> gpui::Task<()> {
    let executor = cx.background_executor().clone();
    cx.foreground_executor().spawn(async move {
        loop {
            for _ in 0..32 {
                if !gtk::events_pending() {
                    break;
                }
                gtk::main_iteration_do(false);
            }
            executor.timer(std::time::Duration::from_millis(16)).await;
        }
    })
}

pub(super) fn snapshot(web: &wry::WebView, done: impl FnOnce(Option<Arc<RenderImage>>) + 'static) {
    web.webview().snapshot(
        SnapshotRegion::Visible,
        SnapshotOptions::TRANSPARENT_BACKGROUND,
        None::<&gtk::gio::Cancellable>,
        move |surface| done(surface.ok().and_then(render_image)),
    );
}

fn render_image(surface: gtk::cairo::Surface) -> Option<Arc<RenderImage>> {
    use gtk::cairo::{Format, ImageSurface};

    let surface = ImageSurface::try_from(surface).ok()?;
    let format = surface.format();
    if !matches!(format, Format::ARgb32 | Format::Rgb24) {
        return None;
    }
    let (width, height) = (
        u32::try_from(surface.width()).ok()?,
        u32::try_from(surface.height()).ok()?,
    );
    if width == 0 || height == 0 {
        return None;
    }
    let mut image = image::RgbaImage::new(width, height);
    surface
        .with_data(|data| {
            for (row, output) in data.chunks_exact(surface.stride() as usize).zip(image.rows_mut()) {
                for (pixel, output) in row.as_chunks::<4>().0.iter().zip(output) {
                    let [b, g, r, a] = u32::from_ne_bytes(*pixel).to_le_bytes();
                    // GPUI uploads BGRA. Cairo's ARGB32 colours are premultiplied.
                    let alpha = if format == Format::Rgb24 { 255 } else { a };
                    let straight = |v| {
                        if alpha == 0 {
                            0
                        } else {
                            ((u16::from(v) * 255) / u16::from(alpha)).min(255) as u8
                        }
                    };
                    *output = image::Rgba([straight(b), straight(g), straight(r), alpha]);
                }
            }
        })
        .ok()?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(image)])))
}
