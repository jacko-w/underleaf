// The WebKit overlay owns input. AppKit receives appearance and surface geometry in CSS pixels.
#[tauri::command]
pub async fn layer_glass(
    window: tauri::WebviewWindow,
    width: f64,
    dark: bool,
    frames: Vec<[f64; 5]>,
    clear: Option<[f64; 5]>,
) -> bool {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, width, dark, frames, clear);
        false
    }
    #[cfg(target_os = "macos")]
    {
        let valid_frame = |f: &[f64; 5]| f.iter().all(|v| v.is_finite());
        if !width.is_finite()
            || width <= 0.0
            || frames.len() > 20
            || !frames.iter().all(valid_frame)
            || !clear.as_ref().is_none_or(valid_frame)
        {
            return false;
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        if window
            .with_webview(move |webview| {
                extern "C" {
                    fn underleaf_glass(
                        view: *mut std::ffi::c_void,
                        width: f64,
                        dark: bool,
                        frames: *const [f64; 5],
                        count: usize,
                        clear: *const [f64; 5],
                    ) -> bool;
                }
                // SAFETY: Tauri runs this closure on the main thread. Both the WKWebView
                // and the frame buffers live through the synchronous call.
                let ok = unsafe {
                    underleaf_glass(
                        webview.inner(),
                        width,
                        dark,
                        frames.as_ptr(),
                        frames.len(),
                        clear.as_ref().map_or(std::ptr::null(), std::ptr::from_ref),
                    )
                };
                let _ = tx.send(ok);
            })
            .is_err()
        {
            return false;
        }
        rx.await.unwrap_or(false)
    }
}
